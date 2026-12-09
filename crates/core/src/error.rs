use thiserror::Error;

/// Errors raised by the core crate.
#[derive(Debug, Error)]
pub enum CoreError {
    #[error("storage error: {0}")]
    Storage(#[from] rusqlite::Error),

    #[error("serialization error: {0}")]
    Serde(#[from] serde_json::Error),

    #[error("invalid media id: {0}")]
    InvalidMediaId(u32),

    #[error("progress {progress} exceeds total {total}")]
    ProgressOutOfRange { progress: u32, total: u32 },

    #[error("score {0} is outside the AniList 0..=100 range")]
    ScoreOutOfRange(f32),

    #[error("invalid colour channel count: expected 4 (RGBA), got {0}")]
    InvalidPixelFormat(usize),

    #[error("cannot resolve application directory: {0}")]
    AppDir(&'static str),

    #[error("filesystem error at {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },

    #[error("database schema version {found} is newer than supported {supported}")]
    SchemaTooNew { found: u32, supported: u32 },
}

impl CoreError {
    pub(crate) fn io(path: impl Into<String>, source: std::io::Error) -> Self {
        CoreError::Io {
            path: path.into(),
            source,
        }
    }
}
