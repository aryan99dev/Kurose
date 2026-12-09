use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension};

use crate::error::CoreError;
use crate::media::{ListStatus, Media, MediaId, MediaKind, MediaListEntry, ProgressUpdate};

const SCHEMA_VERSION: u32 = 1;

/// Local SQLite cache. One connection, WAL, used from a single logical owner.
pub struct Cache {
    conn: Connection,
}

impl Cache {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, CoreError> {
        let conn = Connection::open(path)?;
        Self::from_connection(conn)
    }

    pub fn open_in_memory() -> Result<Self, CoreError> {
        Self::from_connection(Connection::open_in_memory()?)
    }

    fn from_connection(conn: Connection) -> Result<Self, CoreError> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        let cache = Self { conn };
        cache.migrate()?;
        Ok(cache)
    }

    fn migrate(&self) -> Result<(), CoreError> {
        self.conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS meta (
                key   TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS media (
                id          INTEGER PRIMARY KEY,
                kind        TEXT NOT NULL,
                payload     TEXT NOT NULL,
                fetched_at  INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS list_entries (
                media_id        INTEGER PRIMARY KEY,
                status          TEXT NOT NULL,
                dirty           INTEGER NOT NULL DEFAULT 1,
                updated_at_ms   INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS progress_queue (
                queue_id         INTEGER PRIMARY KEY AUTOINCREMENT,
                media_id         INTEGER NOT NULL,
                kind             TEXT NOT NULL,
                progress         INTEGER NOT NULL,
                position_seconds REAL,
                created_at_ms    INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_progress_created
                ON progress_queue(created_at_ms);
            "#,
        )?;

        let found: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'schema_version'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(found) = found {
            let found: u32 = found.parse().unwrap_or(0);
            if found > SCHEMA_VERSION {
                return Err(CoreError::SchemaTooNew {
                    found,
                    supported: SCHEMA_VERSION,
                });
            }
        }
        self.conn.execute(
            "INSERT INTO meta(key, value) VALUES('schema_version', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![SCHEMA_VERSION.to_string()],
        )?;
        Ok(())
    }

    pub fn schema_version(&self) -> Result<u32, CoreError> {
        let value: String = self.conn.query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |r| r.get(0),
        )?;
        Ok(value.parse().unwrap_or(0))
    }

    pub fn upsert_media(&self, media: &Media, fetched_at_ms: i64) -> Result<(), CoreError> {
        let payload = serde_json::to_string(media)?;
        self.conn.execute(
            "INSERT INTO media(id, kind, payload, fetched_at)
             VALUES(?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET
                 kind = excluded.kind,
                 payload = excluded.payload,
                 fetched_at = excluded.fetched_at",
            params![media.id.get(), kind_str(media.kind), payload, fetched_at_ms],
        )?;
        Ok(())
    }

    pub fn media(&self, id: MediaId) -> Result<Option<Media>, CoreError> {
        let payload: Option<String> = self
            .conn
            .query_row(
                "SELECT payload FROM media WHERE id = ?1",
                params![id.get()],
                |r| r.get(0),
            )
            .optional()?;
        match payload {
            Some(json) => Ok(Some(serde_json::from_str(&json)?)),
            None => Ok(None),
        }
    }

    /// Cached media older than `max_age_ms` is considered stale (still returned).
    pub fn media_age_ms(&self, id: MediaId, now_ms: i64) -> Result<Option<i64>, CoreError> {
        let fetched: Option<i64> = self
            .conn
            .query_row(
                "SELECT fetched_at FROM media WHERE id = ?1",
                params![id.get()],
                |r| r.get(0),
            )
            .optional()?;
        Ok(fetched.map(|ts| (now_ms - ts).max(0)))
    }

    pub fn save_list_entry(&self, entry: &MediaListEntry) -> Result<(), CoreError> {
        entry.validate(None)?;
        self.conn.execute(
            "INSERT INTO list_entries(media_id, status, dirty, updated_at_ms)
             VALUES(?1, ?2, ?3, ?4)
             ON CONFLICT(media_id) DO UPDATE SET
                 status = excluded.status,
                 dirty = excluded.dirty,
                 updated_at_ms = excluded.updated_at_ms",
            params![
                entry.media_id.get(),
                status_str(entry.status),
                entry.dirty as i32,
                entry.updated_at_ms
            ],
        )?;
        // The entry body is stored alongside its media payload so lists render offline.
        self.conn.execute(
            "INSERT INTO meta(key, value) VALUES(?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![
                format!("entry:{}", entry.media_id.get()),
                serde_json::to_string(entry)?
            ],
        )?;
        Ok(())
    }

    pub fn list_entry(&self, media_id: MediaId) -> Result<Option<MediaListEntry>, CoreError> {
        let value: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM meta WHERE key = ?1",
                params![format!("entry:{}", media_id.get())],
                |r| r.get(0),
            )
            .optional()?;
        match value {
            Some(json) => Ok(Some(serde_json::from_str(&json)?)),
            None => Ok(None),
        }
    }

    /// Queue a progress write. Duplicate (media, progress) pairs within one session are
    /// coalesced by the caller; the queue itself is append-only.
    pub fn enqueue_progress(&self, update: &ProgressUpdate) -> Result<i64, CoreError> {
        self.conn.execute(
            "INSERT INTO progress_queue(media_id, kind, progress, position_seconds, created_at_ms)
             VALUES(?1, ?2, ?3, ?4, ?5)",
            params![
                update.media_id.get(),
                kind_str(update.kind),
                update.progress,
                update.position_seconds,
                update.created_at_ms
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn pending_progress(&self, limit: usize) -> Result<Vec<(i64, ProgressUpdate)>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT queue_id, media_id, kind, progress, position_seconds, created_at_ms
             FROM progress_queue ORDER BY created_at_ms ASC, queue_id ASC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], |row| {
            let kind: String = row.get(2)?;
            Ok((
                row.get::<_, i64>(0)?,
                ProgressUpdate {
                    media_id: MediaId(row.get::<_, u32>(1)?),
                    kind: kind_from_str(&kind),
                    progress: row.get(3)?,
                    position_seconds: row.get(4)?,
                    created_at_ms: row.get(5)?,
                },
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn ack_progress(&self, queue_id: i64) -> Result<(), CoreError> {
        self.conn.execute(
            "DELETE FROM progress_queue WHERE queue_id = ?1",
            params![queue_id],
        )?;
        Ok(())
    }

    pub fn pending_progress_count(&self) -> Result<u32, CoreError> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM progress_queue", [], |r| r.get(0))?;
        Ok(count as u32)
    }

    pub fn set_kv(&self, key: &str, value: &str) -> Result<(), CoreError> {
        self.conn.execute(
            "INSERT INTO meta(key, value) VALUES(?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn get_kv(&self, key: &str) -> Result<Option<String>, CoreError> {
        Ok(self
            .conn
            .query_row("SELECT value FROM meta WHERE key = ?1", params![key], |r| {
                r.get(0)
            })
            .optional()?)
    }
}

fn kind_str(kind: MediaKind) -> &'static str {
    match kind {
        MediaKind::Anime => "ANIME",
        MediaKind::Manga => "MANGA",
        MediaKind::Novel => "NOVEL",
    }
}

fn kind_from_str(value: &str) -> MediaKind {
    match value {
        "MANGA" => MediaKind::Manga,
        "NOVEL" => MediaKind::Novel,
        _ => MediaKind::Anime,
    }
}

fn status_str(status: ListStatus) -> &'static str {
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
    use crate::media::{MediaKind, MediaTitle};

    fn sample_media(id: u32) -> Media {
        Media {
            id: MediaId(id),
            kind: MediaKind::Anime,
            title: MediaTitle {
                romaji: "Sousou no Frieren".into(),
                english: Some("Frieren: Beyond Journey's End".into()),
                native: None,
                user_preferred: None,
            },
            description: None,
            cover: Default::default(),
            banner: None,
            genres: vec!["Adventure".into()],
            synonyms: vec![],
            format: None,
            status: None,
            season: None,
            season_year: None,
            average_score: Some(90),
            popularity: None,
            episodes: Some(28),
            chapters: None,
            volumes: None,
            duration_minutes: Some(24),
            is_adult: false,
            site_url: None,
            next_airing_episode: None,
        }
    }

    #[test]
    fn media_roundtrip() {
        let cache = Cache::open_in_memory().unwrap();
        let media = sample_media(1);
        cache.upsert_media(&media, 1_000).unwrap();
        assert_eq!(cache.media(MediaId(1)).unwrap().as_ref(), Some(&media));
        assert_eq!(cache.media_age_ms(MediaId(1), 1_500).unwrap(), Some(500));
        assert!(cache.media(MediaId(2)).unwrap().is_none());
        assert_eq!(cache.schema_version().unwrap(), SCHEMA_VERSION);
    }

    #[test]
    fn list_entry_roundtrip_and_dirty_flag() {
        let cache = Cache::open_in_memory().unwrap();
        let mut entry = MediaListEntry::new(MediaId(1), ListStatus::Current, 10);
        entry.progress = 3;
        cache.save_list_entry(&entry).unwrap();
        let loaded = cache.list_entry(MediaId(1)).unwrap().unwrap();
        assert_eq!(loaded, entry);
        assert!(loaded.dirty);
    }

    #[test]
    fn progress_queue_is_fifo_and_ackable() {
        let cache = Cache::open_in_memory().unwrap();
        for (i, progress) in [1u32, 2, 3].iter().enumerate() {
            cache
                .enqueue_progress(&ProgressUpdate {
                    media_id: MediaId(1),
                    kind: MediaKind::Anime,
                    progress: *progress,
                    position_seconds: Some(1200.0),
                    created_at_ms: 100 + i as i64,
                })
                .unwrap();
        }
        assert_eq!(cache.pending_progress_count().unwrap(), 3);
        let pending = cache.pending_progress(2).unwrap();
        assert_eq!(pending.len(), 2);
        assert_eq!(pending[0].1.progress, 1);
        cache.ack_progress(pending[0].0).unwrap();
        let rest = cache.pending_progress(10).unwrap();
        assert_eq!(rest.len(), 2);
        assert_eq!(rest[0].1.progress, 2);
    }
}

impl Cache {
    /// All cached list entries, most recently edited first.
    pub fn all_list_entries(&self) -> Result<Vec<MediaListEntry>, CoreError> {
        let mut statement = self.conn.prepare(
            "SELECT media_id, status, dirty, updated_at_ms
             FROM list_entries ORDER BY updated_at_ms DESC",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (media_id, status, dirty, updated_at_ms) = row?;
            let Ok(media_id) = u32::try_from(media_id) else {
                continue;
            };
            let status = match status.as_str() {
                "CURRENT" | "Current" => ListStatus::Current,
                "PLANNING" | "Planning" => ListStatus::Planning,
                "COMPLETED" | "Completed" => ListStatus::Completed,
                "DROPPED" | "Dropped" => ListStatus::Dropped,
                "PAUSED" | "Paused" => ListStatus::Paused,
                "REPEATING" | "Repeating" => ListStatus::Repeating,
                other => {
                    let _ = other;
                    ListStatus::Current
                }
            };
            let mut entry = MediaListEntry::new(MediaId(media_id), status, updated_at_ms);
            entry.dirty = dirty != 0;
            out.push(entry);
        }
        Ok(out)
    }

    /// Every cached media row. Small libraries fit comfortably in memory.
    pub fn all_media(&self) -> Result<Vec<Media>, CoreError> {
        let mut statement = self.conn.prepare("SELECT payload FROM media")?;
        let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            if let Ok(media) = serde_json::from_str::<Media>(&row?) {
                out.push(media);
            }
        }
        Ok(out)
    }
}
