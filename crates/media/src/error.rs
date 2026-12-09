use thiserror::Error;

#[derive(Debug, Error, PartialEq)]
pub enum MediaError {
    #[error("invalid playback transition from {from:?} on {event:?}")]
    InvalidTransition {
        from: &'static str,
        event: &'static str,
    },

    #[error("speed {0} is outside 0.25..=3.0")]
    SpeedOutOfRange(f32),

    #[error("seek position {position} is outside 0..={duration}")]
    SeekOutOfRange { position: f64, duration: f64 },

    #[error("skip segment end {end} must be greater than start {start}")]
    InvalidSkipSegment { start: f64, end: f64 },

    #[error("page {0} is outside the document")]
    PageOutOfRange(u32),

    #[error("download {0} is not queued")]
    UnknownDownload(u64),

    #[error("download queue is full (limit {0})")]
    QueueFull(u32),
}
