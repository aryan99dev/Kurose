use crate::motion::curve::Easing;
use crate::motion::tokens::{distance, duration};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SharedAxisAxis {
    /// Horizontal sibling navigation (main tabs).
    X,
    /// Vertical stack (sheets and dialogs).
    Y,
    /// Depth (nested subpages).
    Z,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SharedAxisSample {
    pub translate_x: f32,
    pub translate_y: f32,
    pub scale: f32,
    pub alpha: f32,
    pub finished: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SharedAxis {
    pub axis: SharedAxisAxis,
    /// 1 = entering (starts offset, ends at rest), -1 = exiting.
    pub direction: f32,
    pub distance: f32,
    pub duration: f32,
    pub easing: Easing,
}

impl SharedAxis {
    pub fn enter(axis: SharedAxisAxis) -> Self {
        Self::new(axis, 1.0)
    }

    pub fn exit(axis: SharedAxisAxis) -> Self {
        Self::new(axis, -1.0)
    }

    fn new(axis: SharedAxisAxis, direction: f32) -> Self {
        Self {
            axis,
            direction,
            distance: match axis {
                SharedAxisAxis::X => distance::SHARED_AXIS_X,
                SharedAxisAxis::Y => distance::SHARED_AXIS_X,
                SharedAxisAxis::Z => 0.0,
            },
            duration: duration::MEDIUM,
            // The pair uses decelerate for entering, accelerate for exiting.
            easing: if direction > 0.0 {
                Easing::EMPHASIZED_DECELERATE
            } else {
                Easing::EMPHASIZED_ACCELERATE
            },
        }
    }

    pub fn sample(&self, elapsed: f32) -> SharedAxisSample {
        let linear = if self.duration <= f32::EPSILON {
            1.0
        } else {
            (elapsed / self.duration).clamp(0.0, 1.0)
        };
        let p = self.easing.sample(linear);
        // Entering: offset -> 0. Exiting: 0 -> offset.
        let travel = if self.direction > 0.0 { 1.0 - p } else { p };
        let (tx, ty, scale) = match self.axis {
            SharedAxisAxis::X => (self.distance * travel * self.direction.signum(), 0.0, 1.0),
            SharedAxisAxis::Y => (0.0, self.distance * travel * self.direction.signum(), 1.0),
            SharedAxisAxis::Z => {
                let s0 = distance::SHARED_AXIS_Z_SCALE;
                let s = if self.direction > 0.0 {
                    s0 + (1.0 - s0) * p
                } else {
                    1.0 - (1.0 - s0) * p
                };
                (0.0, 0.0, s)
            }
        };
        let alpha = if self.direction > 0.0 { p } else { 1.0 - p };
        SharedAxisSample {
            translate_x: tx,
            translate_y: ty,
            scale,
            alpha: alpha.clamp(0.0, 1.0),
            finished: linear >= 1.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn x_enters_from_right_and_fades_in() {
        let anim = SharedAxis::enter(SharedAxisAxis::X);
        let start = anim.sample(0.0);
        assert_eq!(start.translate_x, distance::SHARED_AXIS_X);
        assert_eq!(start.alpha, 0.0);
        let end = anim.sample(1.0);
        assert_eq!(end.translate_x, 0.0);
        assert_eq!(end.alpha, 1.0);
        assert!(end.finished);
    }

    #[test]
    fn z_scales_from_92_percent() {
        let anim = SharedAxis::enter(SharedAxisAxis::Z);
        assert!((anim.sample(0.0).scale - 0.92).abs() < 1e-6);
        assert!((anim.sample(1.0).scale - 1.0).abs() < 1e-6);
        assert_eq!(anim.sample(0.0).translate_x, 0.0);
    }

    #[test]
    fn exit_is_the_reverse_of_enter() {
        let enter = SharedAxis::enter(SharedAxisAxis::Y);
        let exit = SharedAxis::exit(SharedAxisAxis::Y);
        // Different easing, but the same endpoints.
        assert_eq!(
            enter.sample(0.0).translate_y.abs(),
            exit.sample(1.0).translate_y.abs()
        );
        assert_eq!(enter.sample(1.0).translate_y, exit.sample(0.0).translate_y);
    }

    #[test]
    fn alpha_never_leaves_unit_range() {
        for axis in [SharedAxisAxis::X, SharedAxisAxis::Y, SharedAxisAxis::Z] {
            for direction in [SharedAxis::enter(axis), SharedAxis::exit(axis)] {
                for i in 0..=50 {
                    let s = direction.sample(i as f32 / 50.0);
                    assert!((0.0..=1.0).contains(&s.alpha));
                }
            }
        }
    }
}
