use crate::error::UiError;

/// A CSS-style cubic-bezier easing over the unit square.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CubicBezier {
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
}

impl CubicBezier {
    /// Material 3 standard curve.
    pub const STANDARD: Self = Self {
        x1: 0.2,
        y1: 0.0,
        x2: 0.0,
        y2: 1.0,
    };
    /// Material 3 emphasized decelerate.
    pub const EMPHASIZED_DECELERATE: Self = Self {
        x1: 0.05,
        y1: 0.7,
        x2: 0.1,
        y2: 1.0,
    };
    /// Material 3 emphasized accelerate.
    pub const EMPHASIZED_ACCELERATE: Self = Self {
        x1: 0.3,
        y1: 0.0,
        x2: 0.8,
        y2: 0.15,
    };
    /// Legacy Android decelerate.
    pub const LEGACY_DECELERATE: Self = Self {
        x1: 0.0,
        y1: 0.0,
        x2: 0.2,
        y2: 1.0,
    };

    pub fn new(x1: f32, y1: f32, x2: f32, y2: f32) -> Result<Self, UiError> {
        if !(0.0..=1.0).contains(&x1) || !(0.0..=1.0).contains(&x2) {
            return Err(UiError::InvalidBezier { x1, x2 });
        }
        Ok(Self { x1, y1, x2, y2 })
    }

    pub fn control_points(self) -> (f32, f32, f32, f32) {
        (self.x1, self.y1, self.x2, self.y2)
    }

    /// Evaluate at `t` in 0..=1. Clamps input; output may leave 0..=1 only if the
    /// control points do (they do not: y is unconstrained but x is).
    pub fn sample(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        if t == 0.0 || t == 1.0 {
            return t;
        }
        let x = solve_for_x(t, self.x1, self.x2);
        bezier(x, self.y1, self.y2)
    }
}

fn bezier(t: f32, p1: f32, p2: f32) -> f32 {
    let mt = 1.0 - t;
    3.0 * mt * mt * t * p1 + 3.0 * mt * t * t * p2 + t * t * t
}

fn bezier_derivative(t: f32, p1: f32, p2: f32) -> f32 {
    let mt = 1.0 - t;
    3.0 * mt * mt * p1 + 6.0 * mt * t * (p2 - p1) + 3.0 * t * t * (1.0 - p2)
}

/// Newton-Raphson with a bisection fallback. 8 iterations is enough for the
/// 1/120 s sampling grid while staying branch-light.
fn solve_for_x(x: f32, x1: f32, x2: f32) -> f32 {
    let mut t = x;
    for _ in 0..8 {
        let current = bezier(t, x1, x2);
        let error = current - x;
        if error.abs() < 1e-5 {
            return t;
        }
        let d = bezier_derivative(t, x1, x2);
        if d.abs() < 1e-6 {
            break;
        }
        t = (t - error / d).clamp(0.0, 1.0);
    }
    // Bisection fallback for pathological curves.
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    let mut t = x.clamp(0.0, 1.0);
    for _ in 0..32 {
        let v = bezier(t, x1, x2);
        if (v - x).abs() < 1e-6 {
            return t;
        }
        if v < x {
            lo = t;
        } else {
            hi = t;
        }
        t = (lo + hi) / 2.0;
    }
    t
}

/// Named easing variants, including the overshoot family used by the reference's
/// `over_shoot.xml` (tension 1.4).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Easing {
    Linear,
    Bezier(CubicBezier),
    /// easeOutBack: overshoots the target then settles. Not clamped on purpose.
    Overshoot {
        tension: f32,
    },
    /// easeInOutBack: anticipates backwards, then overshoots.
    AnticipateOvershoot {
        tension: f32,
    },
}

impl Easing {
    pub const STANDARD: Self = Self::Bezier(CubicBezier::STANDARD);
    pub const EMPHASIZED_DECELERATE: Self = Self::Bezier(CubicBezier::EMPHASIZED_DECELERATE);
    pub const EMPHASIZED_ACCELERATE: Self = Self::Bezier(CubicBezier::EMPHASIZED_ACCELERATE);
    pub const LEGACY_DECELERATE: Self = Self::Bezier(CubicBezier::LEGACY_DECELERATE);

    pub fn sample(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Easing::Linear => t,
            Easing::Bezier(curve) => curve.sample(t),
            Easing::Overshoot { tension } => {
                let c1 = 1.70158 * tension.max(0.0);
                let c3 = c1 + 1.0;
                let p = t - 1.0;
                1.0 + c3 * p * p * p + c1 * p * p
            }
            Easing::AnticipateOvershoot { tension } => {
                let c1 = 1.70158 * tension.max(0.0) * 1.525;
                let c2 = c1 * 1.525;
                if t < 0.5 {
                    let p = t * 2.0;
                    0.5 * (p * p * ((c2 + 1.0) * p - c2))
                } else {
                    let p = t * 2.0 - 2.0;
                    0.5 * (p * p * ((c2 + 1.0) * p + c2) + 2.0)
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_hit_endpoints() {
        for easing in [
            Easing::Linear,
            Easing::STANDARD,
            Easing::EMPHASIZED_DECELERATE,
            Easing::EMPHASIZED_ACCELERATE,
            Easing::Overshoot { tension: 1.4 },
            Easing::AnticipateOvershoot { tension: 1.4 },
        ] {
            assert!((easing.sample(0.0)).abs() < 1e-6, "{easing:?}");
            assert!((easing.sample(1.0) - 1.0).abs() < 1e-6, "{easing:?}");
        }
    }

    #[test]
    fn standard_curve_is_monotonic_and_slow_in() {
        let mut previous = 0.0;
        for i in 0..=100 {
            let v = CubicBezier::STANDARD.sample(i as f32 / 100.0);
            assert!(v >= previous - 1e-6, "not monotonic at {i}");
            previous = v;
        }
        // Standard is decelerating: most travel happens early.
        assert!(CubicBezier::STANDARD.sample(0.25) > 0.25);
        // Emphasized accelerate is the opposite.
        assert!(CubicBezier::EMPHASIZED_ACCELERATE.sample(0.25) < 0.25);
    }

    #[test]
    fn overshoot_exceeds_one_then_returns() {
        let easing = Easing::Overshoot { tension: 1.4 };
        let peak = (0..=100)
            .map(|i| easing.sample(i as f32 / 100.0))
            .fold(f32::MIN, f32::max);
        assert!(peak > 1.02, "peak={peak}");
        assert!((easing.sample(1.0) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn invalid_control_points_are_rejected() {
        assert!(CubicBezier::new(-0.1, 0.0, 1.0, 1.0).is_err());
        assert!(CubicBezier::new(0.1, 0.0, 1.2, 1.0).is_err());
        assert!(CubicBezier::new(0.1, 0.0, 0.9, 1.0).is_ok());
    }

    #[test]
    fn sampling_is_deterministic_across_call_order() {
        let curve = CubicBezier::EMPHASIZED_DECELERATE;
        let forward: Vec<f32> = (0..50).map(|i| curve.sample(i as f32 / 49.0)).collect();
        let backward: Vec<f32> = (0..50)
            .rev()
            .map(|i| curve.sample(i as f32 / 49.0))
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        assert_eq!(forward, backward);
    }
}
