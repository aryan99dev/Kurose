//! SVG stroke-dashoffset drawing for the Kurose mark.
//!
//! Path lengths are measured from `assets/logo.svg` (viewBox 0 0 128 128) and kept
//! here so the splash and login can draw without an SVG runtime.

pub const ROUNDED_FRAME_LENGTH: f32 = 329.0;
pub const VERTICAL_STEM_LENGTH: f32 = 52.0;
pub const CHEVRON_LENGTH: f32 = 72.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LogoDraw {
    /// Total draw time for all strokes.
    pub duration: f32,
    /// Delay between the frame, the stem and the chevron.
    pub stagger: f32,
}

impl Default for LogoDraw {
    fn default() -> Self {
        Self {
            duration: 1.1,
            stagger: 0.12,
        }
    }
}

impl LogoDraw {
    /// 0..1 overall draw progression, eased linearly (stroke reveal reads better
    /// linearly than with a strong decelerate).
    pub fn progress(&self, elapsed: f32) -> f32 {
        if self.duration <= f32::EPSILON {
            1.0
        } else {
            (elapsed / self.duration).clamp(0.0, 1.0)
        }
    }

    fn path_progress(&self, elapsed: f32, index: usize) -> f32 {
        let start = index as f32 * self.stagger;
        let span = (self.duration - start).max(0.001);
        ((elapsed - start) / span).clamp(0.0, 1.0)
    }

    /// Dash offset for a path: length at 0 progress = fully hidden, 0 at 1.
    pub fn dash_offset(&self, path_length: f32, elapsed: f32, index: usize) -> f32 {
        path_length * (1.0 - self.path_progress(elapsed, index))
    }

    /// The three stroke lengths in draw order.
    pub fn lengths(&self) -> [f32; 3] {
        [ROUNDED_FRAME_LENGTH, VERTICAL_STEM_LENGTH, CHEVRON_LENGTH]
    }

    /// Opacity for the accent dot, which appears once the frame closes.
    pub fn dot_alpha(&self, elapsed: f32) -> f32 {
        let p = self.path_progress(elapsed, 0);
        ((p - 0.75) / 0.25).clamp(0.0, 1.0)
    }

    /// Splash exit: translate up with anticipation, matching the reference's
    /// `AnticipateInterpolator` 200 ms exit.
    pub fn exit_offset(&self, elapsed: f32, height: f32) -> f32 {
        let t = (elapsed / 0.2).clamp(0.0, 1.0);
        let eased = crate::motion::curve::Easing::AnticipateOvershoot { tension: 1.0 }.sample(t);
        -height * eased
    }

    pub fn finished(&self, elapsed: f32) -> bool {
        elapsed >= self.duration
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strokes_start_hidden_and_finish_drawn() {
        let logo = LogoDraw::default();
        for (index, length) in logo.lengths().iter().enumerate() {
            assert_eq!(logo.dash_offset(*length, 0.0, index), *length);
            assert!(logo.dash_offset(*length, logo.duration, index).abs() < 1e-3);
        }
    }

    #[test]
    fn stagger_orders_the_paths() {
        let logo = LogoDraw::default();
        let stem = logo.dash_offset(VERTICAL_STEM_LENGTH, logo.stagger * 0.5, 1);
        let frame = logo.dash_offset(ROUNDED_FRAME_LENGTH, logo.stagger * 0.5, 0);
        assert_eq!(stem, VERTICAL_STEM_LENGTH); // not started yet
        assert!(frame < ROUNDED_FRAME_LENGTH); // already drawing
    }

    #[test]
    fn dot_appears_last() {
        let logo = LogoDraw::default();
        assert_eq!(logo.dot_alpha(0.0), 0.0);
        assert!(logo.dot_alpha(logo.duration) > 0.99);
    }

    #[test]
    fn exit_starts_at_rest_and_moves_up() {
        let logo = LogoDraw::default();
        assert_eq!(logo.exit_offset(0.0, 720.0), 0.0);
        // Positive eased progress multiplied by -height moves the splash upward.
        assert!(logo.exit_offset(0.1, 720.0) < 0.0);
        assert!(!logo.exit_offset(0.1, 720.0).is_nan());
    }
}
