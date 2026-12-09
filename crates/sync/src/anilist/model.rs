use serde::{Deserialize, Serialize};

use kurose_core::{
    CoverImage, ListStatus, Media, MediaFormat, MediaId, MediaKind, MediaSeason, MediaStatus,
    MediaTitle,
};

use crate::error::SyncError;

#[derive(Debug, Clone, Deserialize)]
pub struct Viewer {
    pub id: u32,
    pub name: String,
    #[serde(default)]
    pub avatar: Option<Avatar>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Avatar {
    pub large: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiTitle {
    pub romaji: String,
    pub english: Option<String>,
    pub native: Option<String>,
    #[serde(default)]
    pub user_preferred: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ApiCover {
    pub color: Option<String>,
    pub medium: Option<String>,
    pub large: Option<String>,
    pub extra_large: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NextEpisode {
    pub episode: u32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiMedia {
    pub id: u32,
    #[serde(rename = "type")]
    pub kind: String,
    pub title: ApiTitle,
    pub description: Option<String>,
    #[serde(default)]
    pub cover_image: ApiCover,
    pub banner_image: Option<String>,
    #[serde(default)]
    pub genres: Vec<String>,
    #[serde(default)]
    pub synonyms: Vec<String>,
    pub format: Option<MediaFormat>,
    pub status: Option<MediaStatus>,
    pub season: Option<MediaSeason>,
    pub season_year: Option<i32>,
    pub average_score: Option<u8>,
    pub popularity: Option<u32>,
    pub episodes: Option<u32>,
    pub chapters: Option<u32>,
    pub volumes: Option<u32>,
    pub duration: Option<u32>,
    pub is_adult: Option<bool>,
    pub site_url: Option<String>,
    pub next_airing_episode: Option<NextEpisode>,
}

impl ApiMedia {
    pub fn into_media(self) -> Result<Media, SyncError> {
        let kind = match self.kind.as_str() {
            "ANIME" => MediaKind::Anime,
            "MANGA" => MediaKind::Manga,
            other => {
                return Err(SyncError::MalformedResponse(format!(
                    "unknown media type {other:?}"
                )))
            }
        };
        Ok(Media {
            id: MediaId(self.id),
            kind,
            title: MediaTitle {
                romaji: self.title.romaji,
                english: self.title.english,
                native: self.title.native,
                user_preferred: self.title.user_preferred,
            },
            description: self.description,
            cover: CoverImage {
                color: self.cover_image.color,
                medium: self.cover_image.medium,
                large: self.cover_image.large,
                extra_large: self.cover_image.extra_large,
            },
            banner: self.banner_image,
            genres: self.genres,
            synonyms: self.synonyms,
            format: self.format,
            status: self.status,
            season: self.season,
            season_year: self.season_year,
            average_score: self.average_score,
            popularity: self.popularity,
            episodes: self.episodes,
            chapters: self.chapters,
            volumes: self.volumes,
            duration_minutes: self.duration,
            is_adult: self.is_adult.unwrap_or(false),
            site_url: self.site_url,
            next_airing_episode: self.next_airing_episode.map(|n| n.episode),
        })
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageInfo {
    pub has_next_page: bool,
    pub current_page: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SearchPage {
    #[serde(rename = "pageInfo")]
    pub page_info: PageInfo,
    pub media: Vec<ApiMedia>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiListEntry {
    pub id: u32,
    pub status: Option<String>,
    pub score: Option<f32>,
    pub progress: Option<u32>,
    pub media: ApiMedia,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiListGroup {
    pub name: String,
    pub status: Option<String>,
    #[serde(default)]
    pub entries: Vec<ApiListEntry>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiListCollection {
    #[serde(default)]
    pub lists: Vec<ApiListGroup>,
}

impl ApiListCollection {
    pub fn into_entries(self) -> Vec<(kurose_core::Media, kurose_core::MediaListEntry)> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        let mut out = Vec::new();
        for group in self.lists {
            for entry in group.entries {
                let media = match entry.media.into_media() {
                    Ok(media) => media,
                    Err(_) => continue,
                };
                let status = entry
                    .status
                    .as_deref()
                    .and_then(parse_status)
                    .unwrap_or(ListStatus::Current);
                let mut list_entry = kurose_core::MediaListEntry::new(media.id, status, now);
                list_entry.progress = entry.progress.unwrap_or(0);
                list_entry.score = entry.score.unwrap_or(0.0);
                list_entry.dirty = false;
                out.push((media, list_entry));
            }
        }
        out
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelationEdge {
    pub relation_type: Option<String>,
    pub node: ApiMedia,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ApiRelations {
    #[serde(default)]
    pub edges: Vec<RelationEdge>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SavedEntry {
    pub id: u32,
    pub status: Option<String>,
    pub score: Option<f32>,
    pub progress: Option<u32>,
}

impl SavedEntry {
    pub fn status(&self) -> Option<ListStatus> {
        self.status.as_deref().and_then(parse_status)
    }
}

fn parse_status(value: &str) -> Option<ListStatus> {
    Some(match value {
        "CURRENT" => ListStatus::Current,
        "PLANNING" => ListStatus::Planning,
        "COMPLETED" => ListStatus::Completed,
        "DROPPED" => ListStatus::Dropped,
        "PAUSED" => ListStatus::Paused,
        "REPEATING" => ListStatus::Repeating,
        _ => return None,
    })
}

/// A partial list-entry update. `None` fields are omitted from the mutation so the
/// server keeps their current values.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ListEntryInput {
    pub media_id: MediaId,
    pub status: Option<ListStatus>,
    pub score: Option<f32>,
    pub progress: Option<u32>,
}

impl ListEntryInput {
    pub fn progress(media_id: MediaId, progress: u32) -> Self {
        Self {
            media_id,
            status: None,
            score: None,
            progress: Some(progress),
        }
    }

    pub fn validate(&self) -> Result<(), SyncError> {
        if let Some(score) = self.score {
            if !(0.0..=100.0).contains(&score) || score.is_nan() {
                return Err(SyncError::MalformedResponse(format!(
                    "score {score} outside 0..=100"
                )));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct ApiError {
    pub message: String,
    #[serde(default)]
    pub status: Option<u16>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Envelope<T> {
    pub data: Option<T>,
    #[serde(default)]
    pub errors: Option<Vec<ApiError>>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn api_media_converts() {
        let value = json!({
            "id": 154587,
            "type": "ANIME",
            "title": {"romaji": "Sousou no Frieren", "english": "Frieren", "native": null},
            "description": "A journey.",
            "coverImage": {"color": "#a8c7fa", "large": "https://img.test/l.jpg"},
            "bannerImage": null,
            "genres": ["Adventure"],
            "synonyms": [],
            "format": "TV",
            "status": "FINISHED",
            "season": "FALL",
            "seasonYear": 2023,
            "averageScore": 90,
            "popularity": 500000,
            "episodes": 28,
            "chapters": null,
            "volumes": null,
            "duration": 24,
            "isAdult": false,
            "siteUrl": "https://anilist.co/anime/154587",
            "nextAiringEpisode": null
        });
        let api: ApiMedia = serde_json::from_value(value).unwrap();
        let media = api.into_media().unwrap();
        assert_eq!(media.id, MediaId(154587));
        assert_eq!(media.kind, MediaKind::Anime);
        assert_eq!(media.display_title(), "Frieren");
        assert_eq!(media.episodes, Some(28));
        assert_eq!(media.format, Some(MediaFormat::Tv));
    }

    #[test]
    fn unknown_media_type_fails() {
        let value = json!({
            "id": 1,
            "type": "NOVEL",
            "title": {"romaji": "x"}
        });
        let api: ApiMedia = serde_json::from_value(value).unwrap();
        assert!(api.into_media().is_err());
    }

    #[test]
    fn invalid_score_rejected() {
        let input = ListEntryInput {
            media_id: MediaId(1),
            status: None,
            score: Some(f32::NAN),
            progress: None,
        };
        assert!(input.validate().is_err());
    }
}
