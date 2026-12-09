//! OAuth2 login flows.
//!
//! **AniList** supports only the implicit grant and the authorization-code grant
//! with a client secret; it has no PKCE, scopes, or refresh tokens (verified against
//! `docs.anilist.co/guide/auth`). A desktop binary must not ship a secret, so Kurose's
//! built-in AniList profile uses the implicit grant and the documented Auth Pin page
//! (`https://anilist.co/api/v2/oauth/pin/{client_id}`) with a loopback/custom-scheme
//! redirect. PKCE is implemented for trackers that do support public clients
//! (MAL, ComicK) and is never claimed for AniList.
//!
//! Tokens are long-lived for AniList (~1 year), so expiry means re-authentication.

use std::collections::BTreeMap;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use rand::RngCore;
use sha2::{Digest, Sha256};

use crate::error::AuthError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PkcePair {
    verifier: String,
    challenge: String,
}

impl PkcePair {
    /// Generate a 43-character verifier from 32 bytes of OS randomness.
    pub fn generate() -> Result<Self, AuthError> {
        let mut bytes = [0u8; 32];
        rand::rngs::OsRng
            .try_fill_bytes(&mut bytes)
            .map_err(|e| AuthError::Random(e.to_string()))?;
        Self::from_verifier(URL_SAFE_NO_PAD.encode(bytes))
    }

    pub fn from_verifier(verifier: impl Into<String>) -> Result<Self, AuthError> {
        let verifier = verifier.into();
        if !(43..=128).contains(&verifier.len()) {
            return Err(AuthError::InvalidVerifier(verifier.len()));
        }
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        Ok(Self {
            verifier,
            challenge,
        })
    }

    pub fn verifier(&self) -> &str {
        &self.verifier
    }

    pub fn challenge(&self) -> &str {
        &self.challenge
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthMode {
    /// `response_type=code`, exchanged at the token endpoint.
    Code,
    /// `response_type=token`, token arrives in the redirect fragment.
    Implicit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OAuthConfig {
    pub client_id: String,
    pub authorize_endpoint: String,
    pub redirect_uri: String,
    pub scopes: Vec<String>,
    pub mode: AuthMode,
}

impl OAuthConfig {
    /// AniList's public-client profile: implicit grant, no scopes.
    pub fn anilist_implicit(client_id: impl Into<String>, redirect_uri: impl Into<String>) -> Self {
        Self {
            client_id: client_id.into(),
            authorize_endpoint: "https://anilist.co/api/v2/oauth/authorize".to_string(),
            redirect_uri: redirect_uri.into(),
            scopes: Vec::new(),
            mode: AuthMode::Implicit,
        }
    }

    /// Generic authorization-code + PKCE profile (MAL, ComicK, self-hosted).
    pub fn public_client_code(
        client_id: impl Into<String>,
        authorize_endpoint: impl Into<String>,
        redirect_uri: impl Into<String>,
        scopes: &[&str],
    ) -> Self {
        Self {
            client_id: client_id.into(),
            authorize_endpoint: authorize_endpoint.into(),
            redirect_uri: redirect_uri.into(),
            scopes: scopes.iter().map(|s| (*s).to_string()).collect(),
            mode: AuthMode::Code,
        }
    }

    /// AniList's manual token page, used when a custom scheme cannot be registered.
    pub fn anilist_pin_url(client_id: &str) -> String {
        format!("https://anilist.co/api/v2/oauth/pin/{client_id}")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenGrant {
    pub access_token: String,
    pub token_type: Option<String>,
    pub expires_in_seconds: Option<u64>,
}

/// Result of a callback: either a token (implicit) or a code awaiting exchange.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthGrant {
    Token(TokenGrant),
    Code {
        code: String,
        code_verifier: String,
        redirect_uri: String,
    },
}

/// One in-flight login. Holds the state nonce and (for code flows) the PKCE pair.
#[derive(Debug, Clone)]
pub struct LoginFlow {
    config: OAuthConfig,
    pkce: Option<PkcePair>,
    state: String,
    authorize_url: String,
}

impl LoginFlow {
    pub fn start(config: OAuthConfig) -> Result<Self, AuthError> {
        let pkce = match config.mode {
            AuthMode::Code => Some(PkcePair::generate()?),
            AuthMode::Implicit => None,
        };
        let mut state_bytes = [0u8; 16];
        rand::rngs::OsRng
            .try_fill_bytes(&mut state_bytes)
            .map_err(|e| AuthError::Random(e.to_string()))?;
        let state = URL_SAFE_NO_PAD.encode(state_bytes);
        let authorize_url = build_authorize_url(&config, pkce.as_ref(), &state);
        Ok(Self {
            config,
            pkce,
            state,
            authorize_url,
        })
    }

    pub fn authorize_url(&self) -> &str {
        &self.authorize_url
    }

    pub fn state(&self) -> &str {
        &self.state
    }

    pub fn pkce(&self) -> Option<&PkcePair> {
        self.pkce.as_ref()
    }

    pub fn config(&self) -> &OAuthConfig {
        &self.config
    }

    /// Validate the redirect and return the grant. `callback` may be a full URL, a
    /// bare query string, or a fragment.
    pub fn complete(&self, callback: &str) -> Result<AuthGrant, AuthError> {
        let params = parse_params(callback)?;

        if let Some(state) = params.get("state") {
            if state != &self.state {
                return Err(AuthError::StateMismatch {
                    expected: self.state.clone(),
                    actual: state.clone(),
                });
            }
        } else if params.contains_key("code") {
            // A code without a state is not safe to accept.
            return Err(AuthError::StateMismatch {
                expected: self.state.clone(),
                actual: "<missing>".to_string(),
            });
        }

        if let Some(token) = params.get("access_token") {
            return Ok(AuthGrant::Token(TokenGrant {
                access_token: token.clone(),
                token_type: params.get("token_type").cloned(),
                expires_in_seconds: params.get("expires_in").and_then(|v| v.parse().ok()),
            }));
        }

        let code = params.get("code").ok_or(AuthError::MissingGrant)?;
        let verifier = self
            .pkce
            .as_ref()
            .map(|p| p.verifier().to_string())
            .unwrap_or_default();
        Ok(AuthGrant::Code {
            code: code.clone(),
            code_verifier: verifier,
            redirect_uri: self.config.redirect_uri.clone(),
        })
    }
}

fn build_authorize_url(config: &OAuthConfig, pkce: Option<&PkcePair>, state: &str) -> String {
    let mut url = String::with_capacity(256);
    url.push_str(&config.authorize_endpoint);
    url.push(if config.authorize_endpoint.contains('?') {
        '&'
    } else {
        '?'
    });
    let response_type = match config.mode {
        AuthMode::Code => "code",
        AuthMode::Implicit => "token",
    };
    url.push_str("response_type=");
    url.push_str(response_type);
    url.push_str("&client_id=");
    url.push_str(&encode_component(&config.client_id));
    url.push_str("&redirect_uri=");
    url.push_str(&encode_component(&config.redirect_uri));
    url.push_str("&state=");
    url.push_str(&encode_component(state));
    if let Some(pkce) = pkce {
        url.push_str("&code_challenge=");
        url.push_str(&encode_component(pkce.challenge()));
        url.push_str("&code_challenge_method=S256");
    }
    if !config.scopes.is_empty() {
        url.push_str("&scope=");
        url.push_str(&encode_component(&config.scopes.join(" ")));
    }
    url
}

fn parse_params(input: &str) -> Result<BTreeMap<String, String>, AuthError> {
    let raw = input.trim();
    if raw.is_empty() {
        return Err(AuthError::MalformedCallback("empty callback".into()));
    }
    // Prefer the fragment when present, then the query; accept a bare parameter list.
    let candidate = if let Some((_, fragment)) = raw.split_once('#') {
        fragment
    } else if let Some((_, query)) = raw.split_once('?') {
        query
    } else {
        raw
    };
    let mut map = BTreeMap::new();
    for pair in candidate.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = match pair.split_once('=') {
            Some((k, v)) => (k, v),
            None => (pair, ""),
        };
        map.insert(decode_component(key), decode_component(value));
    }
    if map.is_empty() {
        return Err(AuthError::MalformedCallback(raw.to_string()));
    }
    Ok(map)
}

fn encode_component(value: &str) -> String {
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

fn decode_component(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                if let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                    out.push(hi * 16 + lo);
                    i += 3;
                    continue;
                }
                out.push(b'%');
                i += 1;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc7636_vector() {
        let pkce = PkcePair::from_verifier("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk").unwrap();
        assert_eq!(
            pkce.challenge(),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn generated_verifier_has_valid_length() {
        let pkce = PkcePair::generate().unwrap();
        assert_eq!(pkce.verifier().len(), 43);
        assert!(!pkce.challenge().is_empty());
        assert_ne!(pkce.verifier(), pkce.challenge());
    }

    #[test]
    fn anilist_implicit_url_has_no_pkce() {
        let config = OAuthConfig::anilist_implicit("14959", "http://127.0.0.1:18765/callback");
        let flow = LoginFlow::start(config).unwrap();
        let url = flow.authorize_url();
        assert!(url.contains("response_type=token"));
        assert!(!url.contains("code_challenge"));
        assert!(url.contains("client_id=14959"));
        assert!(url.contains(&format!("state={}", flow.state())));
        assert!(url.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A18765%2Fcallback"));
        assert_eq!(
            OAuthConfig::anilist_pin_url("14959"),
            "https://anilist.co/api/v2/oauth/pin/14959"
        );
    }

    #[test]
    fn code_flow_uses_pkce_and_returns_verifier() {
        let config = OAuthConfig::public_client_code(
            "id",
            "https://example.test/auth",
            "kurose://cb",
            &["read"],
        );
        let flow = LoginFlow::start(config).unwrap();
        assert!(flow.authorize_url().contains("response_type=code"));
        assert!(flow.authorize_url().contains("code_challenge_method=S256"));
        assert!(flow.authorize_url().contains("scope=read"));
        let callback = format!("kurose://cb?code=abc&state={}", flow.state());
        match flow.complete(&callback).unwrap() {
            AuthGrant::Code {
                code,
                code_verifier,
                redirect_uri,
            } => {
                assert_eq!(code, "abc");
                assert_eq!(code_verifier, flow.pkce().unwrap().verifier());
                assert_eq!(redirect_uri, "kurose://cb");
            }
            other => panic!("expected code grant, got {other:?}"),
        }
    }

    #[test]
    fn callback_state_is_verified() {
        let config = OAuthConfig::anilist_implicit("14959", "kurose://auth");
        let flow = LoginFlow::start(config).unwrap();
        let bad = "kurose://auth#access_token=x&state=wrong".to_string();
        assert!(matches!(
            flow.complete(&bad),
            Err(AuthError::StateMismatch { .. })
        ));
        let good = format!("kurose://auth#access_token=tok&state={}", flow.state());
        match flow.complete(&good).unwrap() {
            AuthGrant::Token(token) => assert_eq!(token.access_token, "tok"),
            other => panic!("expected token, got {other:?}"),
        }
    }

    #[test]
    fn fragment_tokens_are_supported_for_fallback() {
        let config = OAuthConfig::anilist_implicit("14959", "kurose://auth");
        let flow = LoginFlow::start(config).unwrap();
        let callback = format!(
            "kurose://auth#access_token=tok%2B1&token_type=Bearer&expires_in=31536000&state={}",
            flow.state()
        );
        match flow.complete(&callback).unwrap() {
            AuthGrant::Token(grant) => {
                assert_eq!(grant.access_token, "tok+1");
                assert_eq!(grant.token_type.as_deref(), Some("Bearer"));
                assert_eq!(grant.expires_in_seconds, Some(31_536_000));
            }
            other => panic!("expected token, got {other:?}"),
        }
    }

    #[test]
    fn code_without_state_is_rejected() {
        let config =
            OAuthConfig::public_client_code("id", "https://example.test/auth", "kurose://cb", &[]);
        let flow = LoginFlow::start(config).unwrap();
        assert!(matches!(
            flow.complete("kurose://cb?code=steal"),
            Err(AuthError::StateMismatch { .. })
        ));
    }
}
