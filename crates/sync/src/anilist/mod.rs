pub mod client;
pub mod documents;
pub mod model;

pub const GRAPHQL_ENDPOINT: &str = "https://graphql.anilist.co/";
/// AniList's public Android client id used by Dantotsu. Kurose keeps it only as the
/// default for the implicit grant; users may register their own application id.
pub const DEFAULT_CLIENT_ID: &str = "14959";
