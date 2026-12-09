//! Kurose core: domain model, configuration, cache and colour engine.
//!
//! This crate has no workspace dependencies and no I/O beyond an explicitly
//! provided path. It never performs network access.

pub mod cache;
pub mod config;
pub mod error;
pub mod media;
pub mod palette;

pub use cache::Cache;
pub use config::AppPaths;
pub use error::CoreError;
pub use media::{
    CoverImage, FeedActivity, FuzzyDate, ListStatus, Media, MediaFormat, MediaId, MediaKind,
    MediaListEntry, MediaSeason, MediaStatus, MediaTitle, ProgressUpdate,
};
pub use palette::{ExtractedPalette, MaterialRoles, OkLab, PaletteColor, Rgb};
