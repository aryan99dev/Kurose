//! Tracker synchronisation for Kurose.
//!
//! The crate is transport-agnostic: an [`Transport`] implementation (reqwest in the
//! binary) performs HTTP, and all request/response shapes are typed here. Tokens are
//! never logged and are stored through DPAPI on Windows.

pub mod anilist;
pub mod auth;
pub mod discord;
pub mod error;
pub mod http;
pub mod mal;
pub mod token_store;
pub mod tracker;
pub mod transport;

pub use anilist::client::AniListClient;
pub use auth::{AuthGrant, AuthMode, LoginFlow, OAuthConfig, PkcePair, TokenGrant};
pub use discord::{Activity, DiscordRpc};
pub use error::SyncError;
pub use http::{HttpJson, HttpTransport};
pub use mal::{MalClient, MalOAuth, MalTokens};
pub use token_store::{MalTokens as StoredMalTokens, StoredTokens, TokenStore};
pub use tracker::{Tracker, TrackerService};
pub use transport::{GraphqlRequest, GraphqlResponse, RateLimit, Transport};
