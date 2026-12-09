//! Tracker synchronisation for Kurose.
//!
//! The crate is transport-agnostic: an [`Transport`] implementation (reqwest in the
//! binary) performs HTTP, and all request/response shapes are typed here. Tokens are
//! never logged.

pub mod anilist;
pub mod auth;
pub mod error;
pub mod tracker;
pub mod transport;

pub use anilist::client::AniListClient;
pub use auth::{AuthGrant, AuthMode, LoginFlow, OAuthConfig, PkcePair, TokenGrant};
pub use error::SyncError;
pub use tracker::{Tracker, TrackerService};
pub use transport::{GraphqlRequest, GraphqlResponse, RateLimit, Transport};
