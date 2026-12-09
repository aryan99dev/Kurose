use thiserror::Error;

#[derive(Debug, Error)]
pub enum SyncError {
    #[error("transport error: {0}")]
    Transport(String),

    #[error("HTTP {status} from {endpoint}")]
    Http { status: u16, endpoint: String },

    #[error("GraphQL errors: {0}")]
    Graphql(String),

    #[error("malformed response: {0}")]
    MalformedResponse(String),

    #[error("not authenticated")]
    Unauthenticated,

    #[error("rate limited; retry after {retry_after_seconds:?} seconds")]
    RateLimited { retry_after_seconds: Option<u64> },

    #[error("network error: {0}")]
    Network(String),

    #[error("token store error: {0}")]
    TokenStore(String),

    #[error("core error: {0}")]
    Core(#[from] kurose_core::CoreError),
}

#[derive(Debug, Error, PartialEq)]
pub enum AuthError {
    #[error("callback is missing an authorization code or access token")]
    MissingGrant,

    #[error("OAuth state mismatch: expected {expected}, got {actual}")]
    StateMismatch { expected: String, actual: String },

    #[error("malformed callback URL: {0}")]
    MalformedCallback(String),

    #[error("PKCE verifier must be 43..=128 characters, got {0}")]
    InvalidVerifier(usize),

    #[error("token response is missing access_token")]
    MissingAccessToken,

    #[error("failed to gather OS randomness: {0}")]
    Random(String),
}
