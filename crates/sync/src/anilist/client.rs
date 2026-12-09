use serde::de::DeserializeOwned;
use serde_json::Value;

use kurose_core::{Media, MediaId, MediaKind};

use crate::anilist::documents;
use crate::anilist::model::{
    ApiListCollection, ApiMedia, ApiRelations, ListEntryInput, SavedEntry, SearchPage, Viewer,
};
use crate::anilist::GRAPHQL_ENDPOINT;
use crate::error::SyncError;
use crate::transport::{GraphqlRequest, Transport};

pub struct AniListClient<T> {
    transport: T,
    endpoint: String,
    token: Option<String>,
}

impl<T: Transport> AniListClient<T> {
    pub fn new(transport: T) -> Self {
        Self {
            transport,
            endpoint: GRAPHQL_ENDPOINT.to_string(),
            token: None,
        }
    }

    pub fn with_token(mut self, token: impl Into<String>) -> Self {
        self.token = Some(token.into());
        self
    }

    pub fn set_token(&mut self, token: Option<String>) {
        self.token = token;
    }

    pub fn is_authenticated(&self) -> bool {
        self.token.is_some()
    }

    fn execute(
        &self,
        query: &str,
        variables: Value,
        requires_auth: bool,
    ) -> Result<Value, SyncError> {
        if requires_auth && self.token.is_none() {
            return Err(SyncError::Unauthenticated);
        }
        let request = GraphqlRequest {
            endpoint: self.endpoint.clone(),
            token: self.token.clone(),
            query: query.to_string(),
            variables,
            operation_name: None,
        };
        let response = self.transport.execute(&request)?;
        if response.status == 401 {
            return Err(SyncError::Unauthenticated);
        }
        if response.status == 429 {
            return Err(SyncError::RateLimited {
                retry_after_seconds: response.rate_limit.map(|r| r.backoff_seconds(0)),
            });
        }
        if !response.is_success() {
            return Err(SyncError::Http {
                status: response.status,
                endpoint: self.endpoint.clone(),
            });
        }
        let errors = response.errors();
        if !errors.is_empty() {
            return Err(SyncError::Graphql(errors.join("; ")));
        }
        response
            .body
            .get("data")
            .cloned()
            .filter(|v| !v.is_null())
            .ok_or_else(|| SyncError::MalformedResponse("response has no data".into()))
    }

    fn parse<R: DeserializeOwned>(&self, field: &str, data: Value) -> Result<R, SyncError> {
        let value = data
            .get(field)
            .cloned()
            .ok_or_else(|| SyncError::MalformedResponse(format!("missing {field}")))?;
        serde_json::from_value(value)
            .map_err(|e| SyncError::MalformedResponse(format!("{field}: {e}")))
    }

    pub fn viewer(&self) -> Result<Viewer, SyncError> {
        let data = self.execute(documents::VIEWER, documents::viewer_variables(), true)?;
        self.parse("Viewer", data)
    }

    pub fn media(&self, id: MediaId) -> Result<Media, SyncError> {
        let query = format!("{}\n{}", documents::MEDIA, documents::MEDIA_FIELDS);
        self.media_with_query(&query, id)
    }

    fn media_with_query(&self, query: &str, id: MediaId) -> Result<Media, SyncError> {
        let data = self.execute(query, documents::media_variables(id), false)?;
        let api: ApiMedia = self.parse("Media", data)?;
        api.into_media()
    }

    pub fn search(&self, term: &str, kind: MediaKind, page: u32) -> Result<SearchPage, SyncError> {
        let query = format!("{}\n{}", documents::SEARCH, documents::MEDIA_FIELDS);
        let data = self.execute(&query, documents::search_variables(term, kind, page), false)?;
        self.parse("Page", data)
    }

    pub fn save_entry(&self, input: &ListEntryInput) -> Result<SavedEntry, SyncError> {
        input.validate()?;
        let data = self.execute(
            documents::SAVE_ENTRY,
            documents::save_entry_variables(input),
            true,
        )?;
        self.parse("SaveMediaListEntry", data)
    }

    fn browse(&self, document: &str, kind: MediaKind, page: u32) -> Result<SearchPage, SyncError> {
        let query = format!("{}\n{}", document, documents::MEDIA_FIELDS);
        let data = self.execute(&query, documents::browse_variables(kind, page, 25), false)?;
        self.parse("Page", data)
    }

    pub fn trending(&self, kind: MediaKind, page: u32) -> Result<SearchPage, SyncError> {
        self.browse(documents::TRENDING, kind, page)
    }

    pub fn popular(&self, kind: MediaKind, page: u32) -> Result<SearchPage, SyncError> {
        self.browse(documents::POPULAR, kind, page)
    }

    pub fn list_collection(
        &self,
        user_id: u32,
        kind: MediaKind,
    ) -> Result<ApiListCollection, SyncError> {
        let query = format!("{}\n{}", documents::LIST_COLLECTION, documents::MEDIA_FIELDS);
        let data = self.execute(
            &query,
            documents::list_collection_variables(user_id, kind),
            true,
        )?;
        let collection: ApiListCollection = self.parse("MediaListCollection", data)?;
        Ok(collection)
    }

    pub fn relations(&self, id: MediaId) -> Result<ApiRelations, SyncError> {
        let query = format!("{}\n{}", documents::RELATIONS, documents::MEDIA_FIELDS);
        let data = self.execute(query.as_str(), documents::media_variables(id), false)?;
        let media = data
            .get("Media")
            .cloned()
            .filter(|v| !v.is_null())
            .ok_or_else(|| SyncError::MalformedResponse("missing Media".into()))?;
        serde_json::from_value(
            media
                .get("relations")
                .cloned()
                .unwrap_or_else(|| serde_json::json!({"edges": []})),
        )
        .map_err(|e| SyncError::MalformedResponse(format!("relations: {e}")))
    }

    /// A convenience wrapper used by the progress reporter.
    pub fn update_progress(&self, id: MediaId, progress: u32) -> Result<SavedEntry, SyncError> {
        self.save_entry(&ListEntryInput::progress(id, progress))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::GraphqlResponse;
    use serde_json::json;
    use std::sync::{Arc, Mutex};

    #[derive(Clone)]
    struct MockTransport {
        requests: Arc<Mutex<Vec<GraphqlRequest>>>,
        response: Arc<Mutex<GraphqlResponse>>,
    }

    impl Default for MockTransport {
        fn default() -> Self {
            Self {
                requests: Arc::new(Mutex::new(Vec::new())),
                response: Arc::new(Mutex::new(GraphqlResponse {
                    status: 200,
                    body: json!({}),
                    rate_limit: None,
                })),
            }
        }
    }

    impl MockTransport {
        fn new(status: u16, body: Value) -> Self {
            Self {
                response: Arc::new(Mutex::new(GraphqlResponse {
                    status,
                    body,
                    rate_limit: None,
                })),
                ..Default::default()
            }
        }
    }

    impl Transport for MockTransport {
        fn execute(&self, request: &GraphqlRequest) -> Result<GraphqlResponse, SyncError> {
            self.requests.lock().unwrap().push(request.clone());
            Ok(self.response.lock().unwrap().clone())
        }
    }

    #[test]
    fn save_entry_sends_variables_not_interpolation() {
        let mock = MockTransport::new(
            200,
            json!({"data": {"SaveMediaListEntry": {"id": 9, "status": "CURRENT", "score": 90.0, "progress": 4}}}),
        );
        let client = AniListClient::new(mock.clone()).with_token("token");
        let saved = client
            .save_entry(&ListEntryInput {
                media_id: MediaId(154587),
                status: Some(kurose_core::ListStatus::Current),
                score: Some(90.0),
                progress: Some(4),
            })
            .unwrap();
        assert_eq!(saved.id, 9);
        assert_eq!(saved.progress, Some(4));
        let requests = mock.requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].variables["mediaId"], 154587);
        assert!(!requests[0].query.contains("154587"));
        assert_eq!(requests[0].token.as_deref(), Some("token"));
    }

    #[test]
    fn authenticated_endpoints_reject_missing_token() {
        let mock = MockTransport::new(200, json!({"data": {"Viewer": {"id": 1, "name": "a"}}}));
        let client = AniListClient::new(mock.clone());
        assert!(matches!(client.viewer(), Err(SyncError::Unauthenticated)));
        // No request may reach the network without a token.
        assert!(mock.requests.lock().unwrap().is_empty());
    }

    #[test]
    fn graphql_errors_surface() {
        let mock = MockTransport::new(
            200,
            json!({"errors": [{"message": "Invalid token", "status": 400}]}),
        );
        let client = AniListClient::new(mock).with_token("t");
        match client.viewer() {
            Err(SyncError::Graphql(message)) => assert!(message.contains("Invalid token")),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn rate_limit_carries_retry_hint() {
        let mock = MockTransport::new(429, json!({}));
        let client = AniListClient::new(mock);
        match client.media(MediaId(1)) {
            Err(SyncError::RateLimited { .. }) => {}
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn media_query_returns_domain_media() {
        let mock = MockTransport::new(
            200,
            json!({"data": {"Media": {
                "id": 1, "type": "MANGA",
                "title": {"romaji": "Berserk", "english": "Berserk", "native": null},
                "coverImage": {}, "genres": [], "synonyms": [],
                "chapters": 374, "isAdult": false
            }}}),
        );
        let client = AniListClient::new(mock);
        let media = client.media(MediaId(1)).unwrap();
        assert_eq!(media.kind, MediaKind::Manga);
        assert_eq!(media.chapters, Some(374));
    }

    #[test]
    fn empty_response_is_malformed() {
        let mock = MockTransport::new(200, json!({"data": {"Media": null}}));
        let client = AniListClient::new(mock);
        assert!(matches!(
            client.media(MediaId(1)),
            Err(SyncError::MalformedResponse(_))
        ));
    }

    #[test]
    fn search_passes_page_and_type() {
        let mock = MockTransport::new(
            200,
            json!({"data": {"Page": {"pageInfo": {"hasNextPage": false, "currentPage": 2}, "media": []}}}),
        );
        let client = AniListClient::new(mock.clone());
        let page = client.search("monster", MediaKind::Manga, 2).unwrap();
        assert_eq!(page.page_info.current_page, 2);
        let requests = mock.requests.lock().unwrap();
        assert_eq!(requests[0].variables["type"], "MANGA");
        assert_eq!(requests[0].variables["page"], 2);
    }
}
