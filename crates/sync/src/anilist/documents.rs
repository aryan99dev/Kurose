use serde_json::{json, Value};

use kurose_core::{ListStatus, MediaId, MediaKind};

use crate::anilist::model::ListEntryInput;

pub const MEDIA_FIELDS: &str = r#"
fragment MediaFields on Media {
  id
  type
  title { romaji english native userPreferred }
  description(asHtml: false)
  coverImage { color medium large extraLarge }
  bannerImage
  genres
  synonyms
  format
  status
  season
  seasonYear
  averageScore
  popularity
  episodes
  chapters
  volumes
  duration
  isAdult
  siteUrl
  nextAiringEpisode { episode }
}
"#;

pub const VIEWER: &str = r#"
query Viewer {
  Viewer { id name avatar { large } }
}
"#;

pub const MEDIA: &str = r#"
query Media($id: Int) {
  Media(id: $id) { ...MediaFields }
}
"#;

pub const SEARCH: &str = r#"
query Search($search: String, $type: MediaType, $page: Int) {
  Page(page: $page, perPage: 25) {
    pageInfo { hasNextPage currentPage }
    media(search: $search, type: $type, sort: SEARCH_MATCH) { ...MediaFields }
  }
}
"#;

pub const TRENDING: &str = r#"
query Trending($type: MediaType, $page: Int, $perPage: Int) {
  Page(page: $page, perPage: $perPage) {
    pageInfo { hasNextPage currentPage }
    media(type: $type, sort: TRENDING_DESC, isAdult: false) { ...MediaFields }
  }
}
"#;

pub const POPULAR: &str = r#"
query Popular($type: MediaType, $page: Int, $perPage: Int) {
  Page(page: $page, perPage: $perPage) {
    pageInfo { hasNextPage currentPage }
    media(type: $type, sort: POPULARITY_DESC, isAdult: false) { ...MediaFields }
  }
}
"#;

pub const LIST_COLLECTION: &str = r#"
query ListCollection($userId: Int, $type: MediaType) {
  MediaListCollection(userId: $userId, type: $type) {
    lists {
      name
      status
      entries {
        id
        status
        score
        progress
        media { ...MediaFields }
      }
    }
  }
}
"#;

pub const RELATIONS: &str = r#"
query Relations($id: Int) {
  Media(id: $id) {
    relations {
      edges {
        relationType
        node { ...MediaFields }
      }
    }
  }
}
"#;

pub const SAVE_ENTRY: &str = r#"
mutation SaveEntry($mediaId: Int, $status: MediaListStatus, $score: Float, $progress: Int) {
  SaveMediaListEntry(mediaId: $mediaId, status: $status, score: $score, progress: $progress) {
    id
    status
    score
    progress
  }
}
"#;

pub const DELETE_ENTRY: &str = r#"
mutation DeleteEntry($id: Int) {
  DeleteMediaListEntry(id: $id) { deleted }
}
"#;

pub const TOGGLE_FAVOURITE: &str = r#"
mutation ToggleFavourite($animeId: Int, $mangaId: Int) {
  ToggleFavourite(animeId: $animeId, mangaId: $mangaId) {
    anime { nodes { id } }
    manga { nodes { id } }
  }
}
"#;

/// `documents` are static; user values always travel in `variables`.
pub fn viewer_variables() -> Value {
    json!({})
}

pub fn media_variables(id: MediaId) -> Value {
    json!({ "id": id.get() })
}

pub fn search_variables(search: &str, kind: MediaKind, page: u32) -> Value {
    json!({
        "search": search,
        "type": match kind {
            MediaKind::Anime => "ANIME",
            MediaKind::Manga | MediaKind::Novel => "MANGA",
        },
        "page": page.max(1),
    })
}

pub fn browse_variables(kind: MediaKind, page: u32, per_page: u32) -> Value {
    json!({
        "type": match kind {
            MediaKind::Anime => "ANIME",
            MediaKind::Manga | MediaKind::Novel => "MANGA",
        },
        "page": page.max(1),
        "perPage": per_page.clamp(1, 50),
    })
}

pub fn list_collection_variables(user_id: u32, kind: MediaKind) -> Value {
    json!({
        "userId": user_id,
        "type": match kind {
            MediaKind::Anime => "ANIME",
            MediaKind::Manga | MediaKind::Novel => "MANGA",
        },
    })
}

pub fn save_entry_variables(input: &ListEntryInput) -> Value {
    let mut variables = json!({ "mediaId": input.media_id.get() });
    let map = variables.as_object_mut().expect("object literal");
    if let Some(status) = input.status {
        map.insert("status".into(), json!(status_literal(status)));
    }
    if let Some(score) = input.score {
        map.insert("score".into(), json!(score));
    }
    if let Some(progress) = input.progress {
        map.insert("progress".into(), json!(progress));
    }
    variables
}

pub fn status_literal(status: ListStatus) -> &'static str {
    match status {
        ListStatus::Current => "CURRENT",
        ListStatus::Planning => "PLANNING",
        ListStatus::Completed => "COMPLETED",
        ListStatus::Dropped => "DROPPED",
        ListStatus::Paused => "PAUSED",
        ListStatus::Repeating => "REPEATING",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn documents_are_static_and_use_variables() {
        for doc in [
            VIEWER,
            MEDIA,
            SEARCH,
            SAVE_ENTRY,
            DELETE_ENTRY,
            TOGGLE_FAVOURITE,
        ] {
            assert!(doc.contains('$') || doc.contains("Viewer"));
            assert!(!doc.contains("${"));
        }
    }

    #[test]
    fn search_variables_map_novel_to_manga() {
        let vars = search_variables("frieren", MediaKind::Novel, 0);
        assert_eq!(vars["type"], "MANGA");
        assert_eq!(vars["page"], 1);
        assert_eq!(vars["search"], "frieren");
    }

    #[test]
    fn save_variables_are_typed() {
        let input = ListEntryInput {
            media_id: MediaId(21),
            status: Some(ListStatus::Current),
            score: Some(85.0),
            progress: Some(12),
        };
        let vars = save_entry_variables(&input);
        assert_eq!(vars["mediaId"], 21);
        assert_eq!(vars["status"], "CURRENT");
        assert_eq!(vars["score"], 85.0);
        assert_eq!(vars["progress"], 12);
    }

    #[test]
    fn injection_attempt_stays_in_variables() {
        let input = ListEntryInput {
            media_id: MediaId(1),
            status: None,
            score: None,
            progress: None,
        };
        let vars = save_entry_variables(&input);
        assert!(!SAVE_ENTRY.contains("1"));
        assert_eq!(vars["mediaId"], 1);
    }
}
