use crate::motion::curve::Easing;
use crate::motion::timeline::Track;
use crate::motion::tokens::{distance, duration, stagger};

/// Per-item cascade for grids, search results and carousels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stagger {
    pub step: f32,
    pub cap: f32,
    pub duration: f32,
    pub travel: f32,
    pub easing: Easing,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StaggerSample {
    pub translate_y: f32,
    pub alpha: f32,
    pub finished: bool,
}

impl Default for Stagger {
    fn default() -> Self {
        Self {
            step: stagger::STEP,
            cap: stagger::CAP,
            duration: duration::MEDIUM,
            travel: distance::STAGGER_Y,
            easing: Easing::EMPHASIZED_DECELERATE,
        }
    }
}

impl Stagger {
    pub fn delay_for(&self, index: usize) -> f32 {
        (index as f32 * self.step.max(0.0)).min(self.cap.max(0.0))
    }

    pub fn sample(&self, index: usize, elapsed: f32) -> StaggerSample {
        let track = Track::new(self.delay_for(index), self.duration, self.easing);
        let sample = track.sample(elapsed);
        StaggerSample {
            translate_y: self.travel * (1.0 - sample.progress),
            alpha: sample.progress.clamp(0.0, 1.0),
            finished: sample.finished,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_item_has_no_delay() {
        let s = Stagger::default();
        assert_eq!(s.delay_for(0), 0.0);
        assert!(s.sample(0, 0.0).alpha < 0.01);
        assert_eq!(s.sample(0, 0.0).translate_y, distance::STAGGER_Y);
        assert!(s.sample(0, 1.0).finished);
    }

    #[test]
    fn cascade_is_capped_and_ordered() {
        let s = Stagger::default();
        for index in [1usize, 5, 50, 500] {
            assert!(s.delay_for(index) <= stagger::CAP);
        }
        assert!(s.delay_for(3) > s.delay_for(2));
        // A later item is still hidden while an earlier one is arriving.
        assert!(s.sample(20, 0.05).alpha == 0.0);
        assert!(s.sample(1, 0.05).alpha > 0.0);
    }

    #[test]
    fn translate_returns_to_zero() {
        let s = Stagger::default();
        let last = s.sample(7, 2.0);
        assert_eq!(last.translate_y, 0.0);
        assert_eq!(last.alpha, 1.0);
    }
}
