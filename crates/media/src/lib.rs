//! Playback, reading and downloading primitives.
//!
//! Everything here is UI- and backend-agnostic: libmpv, the renderer and file I/O are
//! supplied by the binary through narrow interfaces. State machines are pure so they
//! can be tested without a device.

pub mod aniskip;
pub mod download;
pub mod download_engine;
pub mod epub;
pub mod error;
pub mod http;
pub mod mpv;
pub mod player;
pub mod progress;
pub mod reader;

pub use aniskip::{AniSkipClient, AniSkipSchedule, SkipHint, SkipKind, SkipSegment};
pub use download::{DownloadQueue, DownloadState, DownloadTask};
pub use download_engine::{DownloadProgress, Downloader};
pub use epub::{EpubBook, EpubChapter};
pub use mpv::{Mpv, MpvEventInfo};
pub use error::MediaError;
pub use player::{PlaybackEvent, PlaybackState, Player};
pub use progress::{ProgressDecision, ProgressReporter, SyncReason};
pub use reader::{PagePair, ReaderMode, ReaderPrefs};
