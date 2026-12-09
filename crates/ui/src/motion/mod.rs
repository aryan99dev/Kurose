//! Time-driven motion primitives. Every sampler is pure: `sample(seconds)`.
//!
//! No module in here reads a clock, allocates per frame, or mutates global state.

pub mod container;
pub mod curve;
pub mod fling;
pub mod logo;
pub mod parallax;
pub mod pill;
pub mod shared_axis;
pub mod shimmer;
pub mod spring;
pub mod stagger;
pub mod timeline;
pub mod tokens;

/// Global motion preferences, derived from Windows' animation settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MotionPrefs {
    /// When true, all non-essential movement collapses to a short fade.
    pub reduced: bool,
    /// Upper bound requested from the compositor; implementations clamp to the display.
    pub max_fps: u32,
}

impl Default for MotionPrefs {
    fn default() -> Self {
        Self {
            reduced: false,
            max_fps: 120,
        }
    }
}

impl MotionPrefs {
    pub fn reduced() -> Self {
        Self {
            reduced: true,
            max_fps: 60,
        }
    }

    /// Duration after applying the reduced-motion rule: at most 100 ms.
    pub fn duration(&self, seconds: f32) -> f32 {
        if self.reduced {
            seconds.clamp(0.0, 0.1)
        } else {
            seconds.max(0.0)
        }
    }

    /// Frame interval in seconds for this preference.
    pub fn frame_interval(&self) -> f32 {
        let fps = self.max_fps.clamp(30, 240) as f32;
        1.0 / fps
    }
}
