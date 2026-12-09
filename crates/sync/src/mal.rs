//! MyAnimeList v2 API and OAuth2 + PKCE.
//!
//! MAL supports the authorization-code grant with PKCE for public clients. Tokens
//! expire after one hour and include a refresh token. This module only touches
//! `myanimelist.net`; it owns no content endpoints.

use kurose_core::ListStatus;
use serde::Deserialize;
use serde_json::Value;

use crate::error::SyncError;
use crate::http::HttpJson;
pub use crate::token_store::MalTokens;

pub const MAL_AUTHORIZE_ENDPOINT: &str = "https://myanimelist.net/v1/oauth2/authorize";
pub const MAL_TOKEN_ENDPOINT: &str = "https://myanimelist.net/v1/oauth2/token";
pub const MAL_API_BASE: &str = "https://api.myanimelist.net/v2";
pub const MAL_SCOPES: &str = "read write";

#[derive(Debug, Clone)]
pub struct MalOAuth {
    pub client_id: String,
    pub redirect_uri: String,
}

impl MalOAuth {
    pub fn new(client_id: impl Into<String>, redirect_uri: impl Into<String>) -> Self {
        Self {
            client_id: client_id.into(),
            redirect_uri: redirect_uri.into(),
        }
    }

    pub fn authorize_url(&self, code_challenge: &str, state: &str) -> String {
        format!(
            "{MAL_AUTHORIZE_ENDPOINT}?response_type=code&client_id={}&redirect_uri={}&code_challenge={}&code_challenge_method=S256&state={}&scope={}",
            encode(&self.client_id),
            encode(&self.redirect_uri),
            encode(code_challenge),
            encode(state),
            encode(MAL_SCOPES)
        )
    }

    pub fn exchange_code(
        &self,
        http: &HttpJson,
        code: &str,
        code_verifier: &str,
    ) -> Result<MalTokens, SyncError> {
        let (status, value) = http.post_form_status(
            MAL_TOKEN_ENDPOINT,
            &[
                ("client_id", self.client_id.as_str()),
                ("grant_type", "authorization_code"),
                ("code", code),
                ("redirect_uri", self.redirect_uri.as_str()),
                ("code_verifier", code_verifier),
            ],
        )?;
        tokens_from_response(status, value)
    }

    pub fn refresh(&self, http: &HttpJson, refresh_token: &str) -> Result<MalTokens, SyncError> {
        let (status, value) = http.post_form_status(
            MAL_TOKEN_ENDPOINT,
            &[
                ("client_id", self.client_id.as_str()),
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh_token),
            ],
        )?;
        tokens_from_response(status, value)
    }
}

fn tokens_from_response(status: u16, value: Value) -> Result<MalTokens, SyncError> {
    if !(200..300).contains(&status) {
        let message = value
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("token request failed");
        return Err(SyncError::Graphql(message.to_string()));
    }
    let access_token = value
        .get("access_token")
        .and_then(Value::as_str)
        .ok_or_else(|| SyncError::MalformedResponse("token response has no access_token".into()))?;
    let expires_in = value.get("expires_in").and_then(Value::as_i64);
    let now = now_unix();
    Ok(MalTokens {
        access_token: access_token.to_string(),
        refresh_token: value
            .get("refresh_token")
            .and_then(Value::as_str)
            .map(str::to_string),
        expires_at_unix: expires_in.map(|seconds| now + seconds),
    })
}

fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct MalPicture {
    #[serde(default)]
    pub medium: Option<String>,
    #[serde(default)]
    pub large: Option<String>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct MalMedia {
    pub id: u32,
    pub title: String,
    #[serde(default)]
    pub main_picture: Option<MalPicture>,
    #[serde(default)]
    pub num_episodes: Option<u32>,
    #[serde(default)]
    pub synopsis: Option<String>,
    #[serde(default)]
    pub mean: Option<f64>,
    #[serde(default)]
    pub media_type: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct MalStatus {
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub score: u32,
    #[serde(default)]
    pub num_episodes_watched: u32,
    #[serde(default)]
    pub is_rewatching: bool,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct MalListEntry {
    pub node: MalMedia,
    #[serde(default)]
    pub list_status: MalStatus,
}

/// Authenticated MAL v2 client.
pub struct MalClient {
    http: HttpJson,
    access_token: String,
}

impl MalClient {
    pub fn new(http: HttpJson, access_token: impl Into<String>) -> Self {
        Self {
            http,
            access_token: access_token.into(),
        }
    }

    pub fn search(&self, query: &str, limit: u32) -> Result<Vec<MalMedia>, SyncError> {
        let url = format!(
            "{MAL_API_BASE}/anime?q={}&limit={}&fields=id,title,main_picture,num_episodes,synopsis,mean,media_type",
            encode(query),
            limit.clamp(1, 100)
        );
        let value = self.http.get(&url, Some(&self.access_token))?;
        let entries = value
            .get("data")
            .and_then(Value::as_array)
            .ok_or_else(|| SyncError::MalformedResponse("MAL search has no data".into()))?;
        Ok(entries
            .iter()
            .filter_map(|entry| entry.get("node"))
            .filter_map(|node| serde_json::from_value(node.clone()).ok())
            .collect())
    }

    pub fn user_list(&self) -> Result<Vec<MalListEntry>, SyncError> {
        let url = format!(
            "{MAL_API_BASE}/users/@me/animelist?fields=list_status&limit=1000&nsfw=true"
        );
        let value = self.http.get(&url, Some(&self.access_token))?;
        let entries = value
            .get("data")
            .and_then(Value::as_array)
            .ok_or_else(|| SyncError::MalformedResponse("MAL list has no data".into()))?;
        Ok(entries
            .iter()
            .filter_map(|entry| serde_json::from_value(entry.clone()).ok())
            .collect())
    }

    /// PATCH the user's list entry. `status` is MAL's literal (`watching`, `completed`...).
    pub fn update_status(
        &self,
        anime_id: u32,
        status: &str,
        score: u32,
        watched_episodes: u32,
    ) -> Result<(), SyncError> {
        let url = format!("{MAL_API_BASE}/anime/{anime_id}/my_list_status");
        let score = score.min(10).to_string();
        let watched = watched_episodes.to_string();
        self.http.patch_form(
            &url,
            &self.access_token,
            &[
                ("status", status),
                ("score", &score),
                ("num_watched_episodes", &watched),
            ],
        )?;
        Ok(())
    }

    pub fn push_entry(&self, entry: &kurose_core::MediaListEntry) -> Result<(), SyncError> {
        let score = if entry.score > 10.0 {
            (entry.score / 10.0).round() as u32
        } else {
            entry.score.round() as u32
        };
        let watched = if entry.progress > 0 && entry.progress <= 1 && entry.status != ListStatus::Completed {
            entry.progress
        } else {
            entry.progress
        };
        self.update_status(
            entry.media_id.get(),
            mal_status_literal(entry.status),
            score,
            watched,
        )
    }
}

pub fn mal_status_literal(status: ListStatus) -> &'static str {
    match status {
        ListStatus::Current | ListStatus::Repeating => "watching",
        ListStatus::Planning => "plan_to_watch",
        ListStatus::Completed => "completed",
        ListStatus::Dropped => "dropped",
        ListStatus::Paused => "on_hold",
    }
}

pub fn status_from_mal(value: &str) -> Option<ListStatus> {
    Some(match value {
        "watching" => ListStatus::Current,
        "completed" => ListStatus::Completed,
        "plan_to_watch" => ListStatus::Planning,
        "dropped" => ListStatus::Dropped,
        "on_hold" => ListStatus::Paused,
        _ => return None,
    })
}

fn encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authorize_url_has_pkce_and_scopes() {
        let oauth = MalOAuth::new("cid", "http://127.0.0.1:1234/cb");
        let url = oauth.authorize_url("challenge", "state");
        assert!(url.starts_with(MAL_AUTHORIZE_ENDPOINT));
        assert!(url.contains("response_type=code"));
        assert!(url.contains("code_challenge=challenge"));
        assert!(url.contains("code_challenge_method=S256"));
        assert!(url.contains("scope=read%20write"));
        assert!(url.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A1234%2Fcb"));
    }

    #[test]
    fn statuses_round_trip() {
        for status in [
            ListStatus::Current,
            ListStatus::Planning,
            ListStatus::Completed,
            ListStatus::Dropped,
            ListStatus::Paused,
            ListStatus::Repeating,
        ] {
            let literal = mal_status_literal(status);
            assert!(status_from_mal(literal).is_some(), "{literal}");
        }
        assert_eq!(status_from_mal("watching"), Some(ListStatus::Current));
        assert_eq!(status_from_mal("bogus"), None);
    }

    #[test]
    fn token_errors_surface() {
        let err = tokens_from_response(400, serde_json::json!({"message": "invalid_grant"})).unwrap_err();
        assert!(err.to_string().contains("invalid_grant"));
    }

    #[test]
    fn token_response_parses_expiry() {
        let tokens = tokens_from_response(
            200,
            serde_json::json!({"access_token": "a", "refresh_token": "r", "expires_in": 3600}),
        )
        .unwrap();
        assert_eq!(tokens.access_token, "a");
        assert_eq!(tokens.refresh_token.as_deref(), Some("r"));
        assert!(tokens.expires_at_unix.unwrap() > 1_600_000_000);
    }

    #[test]
    fn mal_media_deserializes() {
        let media: MalMedia = serde_json::from_value(serde_json::json!({
            "id": 21,
            "title": "One Piece",
            "main_picture": {"medium": "m", "large": "l"},
            "num_episodes": 1100
        }))
        .unwrap();
        assert_eq!(media.id, 21);
        assert_eq!(media.num_episodes, Some(1100));
    }
}
