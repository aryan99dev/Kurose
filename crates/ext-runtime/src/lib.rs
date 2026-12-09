//! User-installed content extensions.
//!
//! The binary ships this host only: no content domain, selector or resolver lives in
//! the crate. Extensions are user packages under `%APPDATA%\Kurose\extensions`.

pub mod domain;
pub mod error;
pub mod host;
pub mod http;
pub mod install;
pub mod manifest;
pub mod sandbox;
pub mod sniffer;

pub use domain::{DomainResolver, MirrorState};
pub use error::ExtError;
pub use host::{
    ChapterRef, EpisodeRef, ExtensionHost, LoadedExtension, MediaInfo, SearchHit, StreamSource,
    SubtitleTrack,
};
pub use install::{import_kext, InstalledExtension, MAX_PACKAGE_BYTES};
pub use manifest::{Capability, Language, Manifest, MAX_MANIFEST_BYTES};
pub use sandbox::{require_capability, ScriptHost, ScriptLimits};
pub use sniffer::{capture_stream, CapturedStream, SnifferConfig, StreamKind};
