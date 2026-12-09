use thiserror::Error;

#[derive(Debug, Error)]
pub enum ExtError {
    #[error("manifest is {actual} bytes, limit is {limit}")]
    ManifestTooLarge { actual: usize, limit: usize },

    #[error("invalid manifest JSON: {0}")]
    ManifestJson(#[from] serde_json::Error),

    #[error("manifest field {field}: {reason}")]
    InvalidField { field: &'static str, reason: String },

    #[error("unsupported extension api_version {0} (supported: 1)")]
    UnsupportedApiVersion(u32),

    #[error("extension declares no capabilities")]
    NoCapabilities,

    #[error("extension {0} is already installed")]
    AlreadyInstalled(String),

    #[error("package is not a valid .kext archive: {0}")]
    InvalidArchive(String),

    #[error("package entry {path:?} is unsafe: {reason}")]
    UnsafeEntry { path: String, reason: &'static str },

    #[error("package exceeds the {0} byte limit")]
    PackageTooLarge(usize),

    #[error("package contains too many entries (limit {0})")]
    TooManyEntries(usize),

    #[error("package entry {0} exceeds the per-file limit")]
    EntryTooLarge(String),

    #[error("manifest is not at the archive root")]
    MissingManifest,

    #[error("extension {0} does not declare capability {1}")]
    MissingCapability(String, &'static str),

    #[error("script exceeded its {0} limit")]
    ScriptLimit(&'static str),

    #[error("script error: {0}")]
    Script(String),

    #[error("extension HTTP failed: {0}")]
    Http(String),

    #[error("extension returned invalid output: {0}")]
    InvalidOutput(String),

    #[error("extension {0} is not installed")]
    NotInstalled(String),

    #[error("sniffer error: {0}")]
    Sniffer(String),

    #[error("I/O error at {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
}

impl ExtError {
    pub(crate) fn io(path: impl Into<String>, source: std::io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }
}
