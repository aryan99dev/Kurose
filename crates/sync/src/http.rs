//! Real HTTP transports.
//!
//! [`HttpTransport`] implements the GraphQL [`Transport`] used by the AniList client.
//! [`HttpJson`] is a small helper for the REST trackers (MAL) and AniSkip. Both use a
//! browser-like User-Agent and strict timeouts; nothing here logs tokens or URLs that
//! carry them.

use std::time::Duration;

use reqwest::blocking::{Client, RequestBuilder};
use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, AUTHORIZATION, CONTENT_TYPE, USER_AGENT};
use serde_json::Value;

use crate::error::SyncError;
use crate::transport::{GraphqlRequest, GraphqlResponse, RateLimit, Transport};

pub const DEFAULT_USER_AGENT: &str =
    "Kurose/0.1 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Kurose/0.1";

/// GraphQL-over-HTTP transport backed by `reqwest` (rustls).
#[derive(Clone)]
pub struct HttpTransport {
    client: Client,
}

impl HttpTransport {
    pub fn new() -> Result<Self, SyncError> {
        let client = Client::builder()
            .user_agent(DEFAULT_USER_AGENT)
            .timeout(Duration::from_secs(20))
            .connect_timeout(Duration::from_secs(10))
            .gzip(true)
            .brotli(true)
            .deflate(true)
            .build()
            .map_err(|e| SyncError::Network(e.to_string()))?;
        Ok(Self { client })
    }

    pub fn with_client(client: Client) -> Self {
        Self { client }
    }
}

impl Transport for HttpTransport {
    fn execute(&self, request: &GraphqlRequest) -> Result<GraphqlResponse, SyncError> {
        let mut body = serde_json::json!({
            "query": request.query,
            "variables": request.variables,
        });
        if let Some(name) = &request.operation_name {
            body["operationName"] = Value::String(name.clone());
        }

        let mut builder = self
            .client
            .post(&request.endpoint)
            .header(ACCEPT, "application/json")
            .header(CONTENT_TYPE, "application/json")
            .json(&body);
        if let Some(token) = &request.token {
            builder = builder.bearer_auth(token);
        }

        let response = builder
            .send()
            .map_err(|e| SyncError::Network(e.to_string()))?;
        let status = response.status().as_u16();
        let rate_limit = parse_rate_limit(response.headers());
        let text = response
            .text()
            .map_err(|e| SyncError::Network(e.to_string()))?;
        let body: Value = serde_json::from_str(&text).unwrap_or_else(|_| {
            serde_json::json!({ "errors": [{ "message": format!("non-JSON response ({})", text.len()) }] })
        });
        Ok(GraphqlResponse {
            status,
            body,
            rate_limit,
        })
    }
}

fn parse_rate_limit(headers: &HeaderMap) -> Option<RateLimit> {
    let limit = headers.get("x-ratelimit-limit")?.to_str().ok()?.parse().ok()?;
    let remaining = headers
        .get("x-ratelimit-remaining")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let reset = headers
        .get("x-ratelimit-reset")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<i64>().ok())
        .and_then(|epoch| {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .ok()?
                .as_secs() as i64;
            u64::try_from((epoch - now).max(0)).ok()
        });
    Some(RateLimit {
        limit,
        remaining,
        reset_after_seconds: reset,
    })
}

/// Minimal JSON REST helper. Used for MAL and AniSkip, never for content sites.
#[derive(Clone)]
pub struct HttpJson {
    client: Client,
}

impl HttpJson {
    pub fn new() -> Result<Self, SyncError> {
        let client = Client::builder()
            .user_agent(DEFAULT_USER_AGENT)
            .timeout(Duration::from_secs(20))
            .connect_timeout(Duration::from_secs(10))
            .build()
            .map_err(|e| SyncError::Network(e.to_string()))?;
        Ok(Self { client })
    }

    pub fn get(&self, url: &str, bearer: Option<&str>) -> Result<Value, SyncError> {
        let mut builder = self.client.get(url).header(ACCEPT, "application/json");
        builder = with_bearer(builder, bearer);
        self.send_json(builder)
    }

    pub fn patch_form(
        &self,
        url: &str,
        bearer: &str,
        fields: &[(&str, &str)],
    ) -> Result<Value, SyncError> {
        let builder = self
            .client
            .patch(url)
            .header(ACCEPT, "application/json")
            .form(fields)
            .bearer_auth(bearer);
        self.send_json(builder)
    }

    pub fn post_form(&self, url: &str, fields: &[(&str, &str)]) -> Result<Value, SyncError> {
        let builder = self
            .client
            .post(url)
            .header(ACCEPT, "application/json")
            .form(fields);
        self.send_json(builder)
    }

    pub fn post_form_status(
        &self,
        url: &str,
        fields: &[(&str, &str)],
    ) -> Result<(u16, Value), SyncError> {
        let builder = self.client.post(url).form(fields);
        let response = builder
            .send()
            .map_err(|e| SyncError::Network(e.to_string()))?;
        let status = response.status().as_u16();
        let value = response.json().unwrap_or(Value::Null);
        Ok((status, value))
    }

    fn send_json(&self, builder: RequestBuilder) -> Result<Value, SyncError> {
        let response = builder
            .send()
            .map_err(|e| SyncError::Network(e.to_string()))?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(SyncError::Http {
                status,
                endpoint: response.url().to_string(),
            });
        }
        response
            .json()
            .map_err(|e| SyncError::Network(e.to_string()))
    }

    pub fn client(&self) -> &Client {
        &self.client
    }
}

fn with_bearer(builder: RequestBuilder, bearer: Option<&str>) -> RequestBuilder {
    match bearer {
        Some(token) => {
            let mut value = HeaderValue::from_str(&format!("Bearer {token}"))
                .unwrap_or_else(|_| HeaderValue::from_static(""));
            value.set_sensitive(true);
            builder.header(AUTHORIZATION, value)
        }
        None => builder,
    }
}

pub fn header_value(token: &str) -> Option<HeaderValue> {
    HeaderValue::from_str(token).ok()
}

/// Browser-like header set used by the extension `http` capability.
pub fn browser_headers() -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(USER_AGENT, HeaderValue::from_static(DEFAULT_USER_AGENT));
    headers.insert(
        ACCEPT,
        HeaderValue::from_static("text/html,application/xhtml+xml,application/json;q=0.9,*/*;q=0.8"),
    );
    headers.insert(ACCEPT_LANGUAGE, HeaderValue::from_static("en-US,en;q=0.9"));
    headers
}

use reqwest::header::ACCEPT_LANGUAGE;

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::HeaderValue;

    #[test]
    fn rate_limit_headers_are_parsed() {
        let mut headers = HeaderMap::new();
        headers.insert("x-ratelimit-limit", HeaderValue::from_static("90"));
        headers.insert("x-ratelimit-remaining", HeaderValue::from_static("12"));
        headers.insert(
            "x-ratelimit-reset",
            HeaderValue::from_static("9999999999"),
        );
        let limit = parse_rate_limit(&headers).unwrap();
        assert_eq!(limit.limit, 90);
        assert_eq!(limit.remaining, 12);
        assert!(limit.reset_after_seconds.is_some());
    }

    #[test]
    fn missing_rate_limit_headers_are_ignored() {
        assert!(parse_rate_limit(&HeaderMap::new()).is_none());
    }

    #[test]
    fn transport_construction_succeeds() {
        assert!(HttpTransport::new().is_ok());
        assert!(HttpJson::new().is_ok());
    }
}
