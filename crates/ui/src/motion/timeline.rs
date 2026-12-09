use crate::motion::curve::Easing;
use crate::motion::tokens::stagger;

/// A single delayed, eased track.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Track {
    pub delay: f32,
    pub duration: f32,
    pub easing: Easing,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrackSample {
    /// Eased progress 0..=1 (may exceed for overshoot easings).
    pub progress: f32,
    /// Raw linear progress 0..=1 of the active segment.
    pub linear: f32,
    pub finished: bool,
}

impl Track {
    pub fn new(delay: f32, duration: f32, easing: Easing) -> Self {
        Self {
            delay: delay.max(0.0),
            duration: duration.max(0.0),
            easing,
        }
    }

    pub fn total_duration(&self) -> f32 {
        self.delay + self.duration
    }

    pub fn sample(&self, elapsed: f32) -> TrackSample {
        if elapsed < self.delay {
            return TrackSample {
                progress: self.easing.sample(0.0),
                linear: 0.0,
                finished: false,
            };
        }
        if self.duration <= f32::EPSILON {
            return TrackSample {
                progress: self.easing.sample(1.0),
                linear: 1.0,
                finished: true,
            };
        }
        let linear = ((elapsed - self.delay) / self.duration).clamp(0.0, 1.0);
        TrackSample {
            progress: self.easing.sample(linear),
            linear,
            finished: linear >= 1.0,
        }
    }
}

/// Per-item delay for a staggered cascade: `min(index * step, cap)`.
pub fn stagger_delay(index: usize, step: f32, cap: f32) -> f32 {
    (index as f32 * step.max(0.0)).min(cap.max(0.0))
}

/// Convenience wrapper using the project stagger tokens.
pub fn default_stagger_delay(index: usize) -> f32 {
    stagger_delay(index, stagger::STEP, stagger::CAP)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn track_respects_delay() {
        let track = Track::new(0.1, 0.2, Easing::Linear);
        assert_eq!(track.sample(0.05).progress, 0.0);
        assert_eq!(track.sample(0.2).progress, 0.5);
        assert!(track.sample(0.3).finished);
        assert_eq!(track.total_duration(), 0.3);
    }

    #[test]
    fn zero_duration_is_instant() {
        let track = Track::new(0.0, 0.0, Easing::Linear);
        let sample = track.sample(0.0);
        assert!(sample.finished);
        assert_eq!(sample.progress, 1.0);
    }

    #[test]
    fn stagger_is_capped() {
        assert_eq!(default_stagger_delay(0), 0.0);
        assert_eq!(default_stagger_delay(2), 0.06);
        assert_eq!(default_stagger_delay(100), stagger::CAP);
        // Float accumulation must not push an item past the cap.
        for i in 0..1000 {
            assert!(default_stagger_delay(i) <= stagger::CAP);
        }
    }
}
