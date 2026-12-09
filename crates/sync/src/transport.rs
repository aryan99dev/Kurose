use serde_json::Value;

use crate::error::SyncError;

/// A GraphQL POST. `variables` must be a JSON object; user values never enter `query`.
#[derive(Debug, Clone, PartialEq)]
pub struct GraphqlRequest {
    pub endpoint: String,
    pub token: Option<String>,
    pub query: String,
    pub variables: Value,
    pub operation_name: Option<String>,
}

impl GraphqlRequest {
    pub fn new(query: impl Into<String>, variables: Value) -> Self {
        Self {
            endpoint: "https://graphql.anilist.co/".to_string(),
            token: None,
            query: query.into(),
            variables,
            operation_name: None,
        }
    }

    pub fn with_token(mut self, token: Option<&str>) -> Self {
        self.token = token.map(str::to_string);
        self
    }

    pub fn with_endpoint(mut self, endpoint: impl Into<String>) -> Self {
        self.endpoint = endpoint.into();
        self
    }

    pub fn with_operation(mut self, name: impl Into<String>) -> Self {
        self.operation_name = Some(name.into());
        self
    }

    /// Deterministic coalescing key for in-flight de-duplication.
    pub fn coalesce_key(&self) -> String {
        format!(
            "{}|{}|{}",
            self.endpoint,
            self.operation_name.as_deref().unwrap_or(""),
            self.variables
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateLimit {
    pub limit: u32,
    pub remaining: u32,
    /// Seconds until the window resets, when the server reports it.
    pub reset_after_seconds: Option<u64>,
}

impl RateLimit {
    /// Suggested wait before retrying after a 429. Prefers the server's reset hint,
    /// otherwise exponential backoff capped at 60 s.
    pub fn backoff_seconds(&self, attempt: u32) -> u64 {
        self.reset_after_seconds
            .unwrap_or_else(|| (1u64 << attempt.min(6)).min(60))
            .clamp(1, 300)
    }
}

#[derive(Debug, Clone)]
pub struct GraphqlResponse {
    pub status: u16,
    pub body: Value,
    pub rate_limit: Option<RateLimit>,
}

impl GraphqlResponse {
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub fn errors(&self) -> Vec<String> {
        self.body
            .get("errors")
            .and_then(Value::as_array)
            .map(|errors| {
                errors
                    .iter()
                    .map(|e| {
                        e.get("message")
                            .and_then(Value::as_str)
                            .unwrap_or("unknown GraphQL error")
                            .to_string()
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// Performs HTTP. Implementations own timeouts, TLS and header parsing.
pub trait Transport: Send + Sync {
    fn execute(&self, request: &GraphqlRequest) -> Result<GraphqlResponse, SyncError>;
}

impl<T: Transport + ?Sized> Transport for Box<T> {
    fn execute(&self, request: &GraphqlRequest) -> Result<GraphqlResponse, SyncError> {
        (**self).execute(request)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn coalesce_key_includes_variables() {
        let a = GraphqlRequest::new("query", json!({"id": 1}));
        let b = GraphqlRequest::new("query", json!({"id": 2}));
        assert_ne!(a.coalesce_key(), b.coalesce_key());
        assert_eq!(a.coalesce_key(), a.clone().coalesce_key());
    }

    #[test]
    fn backoff_prefers_server_hint_and_caps() {
        let limit = RateLimit {
            limit: 90,
            remaining: 0,
            reset_after_seconds: Some(42),
        };
        assert_eq!(limit.backoff_seconds(0), 42);
        let unknown = RateLimit {
            limit: 90,
            remaining: 0,
            reset_after_seconds: None,
        };
        assert_eq!(unknown.backoff_seconds(0), 1);
        assert_eq!(unknown.backoff_seconds(3), 8);
        assert_eq!(unknown.backoff_seconds(20), 60);
    }

    #[test]
    fn errors_are_extracted() {
        let response = GraphqlResponse {
            status: 200,
            body: json!({"errors": [{"message": "Too many requests"}]}),
            rate_limit: None,
        };
        assert_eq!(response.errors(), vec!["Too many requests"]);
    }
}
