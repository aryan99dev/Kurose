use serde::{Deserialize, Serialize};

use crate::error::CoreError;

/// AniList media identifier. AniList ids are positive 32-bit integers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MediaId(pub u32);

impl MediaId {
    pub fn new(value: u32) -> Result<Self, CoreError> {
        if value == 0 {
            return Err(CoreError::InvalidMediaId(value));
        }
        Ok(Self(value))
    }

    pub fn get(self) -> u32 {
        self.0
    }
}

impl std::fmt::Display for MediaId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MediaKind {
    Anime,
    Manga,
    Novel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MediaFormat {
    Tv,
    TvShort,
    Movie,
    Special,
    Ova,
    Ona,
    Music,
    Manga,
    Novel,
    OneShot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MediaStatus {
    Finished,
    Releasing,
    NotYetReleased,
    Cancelled,
    Hiatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MediaSeason {
    Winter,
    Spring,
    Summer,
    Fall,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaTitle {
    pub romaji: String,
    pub english: Option<String>,
    pub native: Option<String>,
    #[serde(default)]
    pub user_preferred: Option<String>,
}

impl MediaTitle {
    /// The title shown in lists: user preference, then English, then romaji.
    pub fn display(&self) -> &str {
        self.user_preferred
            .as_deref()
            .filter(|s| !s.is_empty())
            .or(self.english.as_deref().filter(|s| !s.is_empty()))
            .unwrap_or(&self.romaji)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoverImage {
    /// AniList's pre-extracted dominant colour, e.g. `#1a2b3c`.
    pub color: Option<String>,
    pub medium: Option<String>,
    pub large: Option<String>,
    pub extra_large: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FuzzyDate {
    pub year: Option<i32>,
    pub month: Option<u8>,
    pub day: Option<u8>,
}

impl FuzzyDate {
    pub fn is_empty(&self) -> bool {
        self.year.is_none() && self.month.is_none() && self.day.is_none()
    }
}

/// A media entry as cached locally. Fields not needed for offline display are omitted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Media {
    pub id: MediaId,
    pub kind: MediaKind,
    pub title: MediaTitle,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub cover: CoverImage,
    #[serde(default)]
    pub banner: Option<String>,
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
    pub duration_minutes: Option<u32>,
    pub is_adult: bool,
    #[serde(default)]
    pub site_url: Option<String>,
    /// Rows that contain a decimal episode (e.g. 12.5) are allowed: AniList has none,
    /// but extensions may report them, and they sort after the integer episode.
    pub next_airing_episode: Option<u32>,
}

impl Media {
    pub fn display_title(&self) -> &str {
        self.title.display()
    }

    /// Cover URL preferring the largest available image.
    pub fn cover_url(&self) -> Option<&str> {
        self.cover
            .extra_large
            .as_deref()
            .or(self.cover.large.as_deref())
            .or(self.cover.medium.as_deref())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ListStatus {
    Current,
    Planning,
    Completed,
    Dropped,
    Paused,
    Repeating,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MediaListEntry {
    pub media_id: MediaId,
    pub status: ListStatus,
    /// AniList scores are 0..=100 internally; the UI formats per user score format.
    pub score: f32,
    pub progress: u32,
    pub progress_volumes: u32,
    pub repeat: u32,
    pub private: bool,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub started_at: Option<FuzzyDate>,
    #[serde(default)]
    pub completed_at: Option<FuzzyDate>,
    /// Milliseconds since the Unix epoch of the last local edit.
    pub updated_at_ms: i64,
    /// True while an edit still needs to be pushed to the tracker.
    #[serde(default)]
    pub dirty: bool,
}

impl MediaListEntry {
    pub fn new(media_id: MediaId, status: ListStatus, now_ms: i64) -> Self {
        Self {
            media_id,
            status,
            score: 0.0,
            progress: 0,
            progress_volumes: 0,
            repeat: 0,
            private: false,
            notes: None,
            started_at: None,
            completed_at: None,
            updated_at_ms: now_ms,
            dirty: true,
        }
    }

    pub fn validate(&self, totals: Option<(Option<u32>, Option<u32>)>) -> Result<(), CoreError> {
        if !(0.0..=100.0).contains(&self.score) || self.score.is_nan() {
            return Err(CoreError::ScoreOutOfRange(self.score));
        }
        if let Some((episodes, chapters)) = totals {
            if let Some(total) = episodes.or(chapters) {
                if total > 0 && self.progress > total {
                    return Err(CoreError::ProgressOutOfRange {
                        progress: self.progress,
                        total,
                    });
                }
            }
        }
        Ok(())
    }
}

/// A pending progress write, queued offline and replayed by the sync crate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProgressUpdate {
    pub media_id: MediaId,
    pub kind: MediaKind,
    pub progress: u32,
    pub position_seconds: Option<f64>,
    pub created_at_ms: i64,
}

/// One entry in the user's activity feed, normalised across trackers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeedActivity {
    pub id: i64,
    pub user_name: String,
    pub user_avatar: Option<String>,
    pub status: Option<String>,
    pub progress: Option<String>,
    pub media: Option<Media>,
    pub created_at: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn title(romaji: &str, english: Option<&str>) -> MediaTitle {
        MediaTitle {
            romaji: romaji.into(),
            english: english.map(Into::into),
            native: None,
            user_preferred: None,
        }
    }

    #[test]
    fn media_id_rejects_zero() {
        assert!(MediaId::new(0).is_err());
        assert_eq!(MediaId::new(7).unwrap().get(), 7);
    }

    #[test]
    fn display_title_prefers_english_then_romaji() {
        assert_eq!(
            title("Shingeki", Some("Attack on Titan")).display(),
            "Attack on Titan"
        );
        assert_eq!(title("Shingeki", None).display(), "Shingeki");
        assert_eq!(title("Shingeki", Some("")).display(), "Shingeki");
    }

    #[test]
    fn cover_url_prefers_largest() {
        let media = Media {
            id: MediaId(1),
            kind: MediaKind::Anime,
            title: title("A", None),
            description: None,
            cover: CoverImage {
                color: None,
                medium: Some("m".into()),
                large: Some("l".into()),
                extra_large: Some("xl".into()),
            },
            banner: None,
            genres: vec![],
            synonyms: vec![],
            format: None,
            status: None,
            season: None,
            season_year: None,
            average_score: None,
            popularity: None,
            episodes: None,
            chapters: None,
            volumes: None,
            duration_minutes: None,
            is_adult: false,
            site_url: None,
            next_airing_episode: None,
        };
        assert_eq!(media.cover_url(), Some("xl"));
    }

    #[test]
    fn entry_validation_catches_range() {
        let mut entry = MediaListEntry::new(MediaId(1), ListStatus::Current, 0);
        entry.score = 120.0;
        assert!(matches!(
            entry.validate(None),
            Err(CoreError::ScoreOutOfRange(_))
        ));
        entry.score = 80.0;
        entry.progress = 13;
        assert!(matches!(
            entry.validate(Some((Some(12), None))),
            Err(CoreError::ProgressOutOfRange { .. })
        ));
        entry.progress = 12;
        assert!(entry.validate(Some((Some(12), None))).is_ok());
    }
}
