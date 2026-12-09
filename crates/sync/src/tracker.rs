use kurose_core::MediaListEntry;

use crate::anilist::client::AniListClient;
use crate::anilist::model::ListEntryInput;
use crate::error::SyncError;
use crate::transport::Transport;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TrackerService {
    AniList,
    MyAnimeList,
    MangaBaka,
    ComicK,
}

impl TrackerService {
    pub fn name(self) -> &'static str {
        match self {
            TrackerService::AniList => "AniList",
            TrackerService::MyAnimeList => "MyAnimeList",
            TrackerService::MangaBaka => "MangaBaka",
            TrackerService::ComicK => "ComicK",
        }
    }
}

/// Each tracker adapter owns its own translation from the local entry model.
pub trait Tracker {
    fn service(&self) -> TrackerService;

    /// Push a local entry. Implementations should be idempotent: replaying the same
    /// entry must not double-count progress.
    fn push_entry(&self, entry: &MediaListEntry) -> Result<(), SyncError>;
}

impl<T: Transport> Tracker for AniListClient<T> {
    fn service(&self) -> TrackerService {
        TrackerService::AniList
    }

    fn push_entry(&self, entry: &MediaListEntry) -> Result<(), SyncError> {
        let input = ListEntryInput {
            media_id: entry.media_id,
            status: Some(entry.status),
            score: Some(entry.score),
            progress: Some(entry.progress),
        };
        self.save_entry(&input).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_names_are_stable() {
        assert_eq!(TrackerService::AniList.name(), "AniList");
        assert_eq!(TrackerService::MyAnimeList.name(), "MyAnimeList");
    }
}
