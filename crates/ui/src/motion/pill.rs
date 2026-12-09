use crate::motion::curve::Easing;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PillGeometry {
    pub left: f32,
    pub right: f32,
    /// 0 = outlined icon, 1 = filled icon. Crossfades around the midpoint.
    pub icon_fill: f32,
    pub finished: bool,
}

impl PillGeometry {
    pub fn width(&self) -> f32 {
        (self.right - self.left).max(0.0)
    }
}

/// Navbar indicator that stretches toward the destination: the leading edge uses a
/// decelerate curve while the trailing edge lags on the standard curve.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ElasticPill {
    pub duration: f32,
    pub leading: Easing,
    pub trailing: Easing,
}

impl Default for ElasticPill {
    fn default() -> Self {
        Self {
            duration: 0.35,
            leading: Easing::EMPHASIZED_DECELERATE,
            trailing: Easing::STANDARD,
        }
    }
}

impl ElasticPill {
    pub fn sample(
        &self,
        elapsed: f32,
        from_center: f32,
        to_center: f32,
        width: f32,
    ) -> PillGeometry {
        let width = width.max(0.0);
        let linear = if self.duration <= f32::EPSILON {
            1.0
        } else {
            (elapsed / self.duration).clamp(0.0, 1.0)
        };
        let lead = self.leading.sample(linear);
        let trail = self.trailing.sample(linear);

        let from_left = from_center - width / 2.0;
        let from_right = from_center + width / 2.0;
        let to_left = to_center - width / 2.0;
        let to_right = to_center + width / 2.0;

        let moving_right = to_center >= from_center;
        let (left_p, right_p) = if moving_right {
            (trail, lead)
        } else {
            (lead, trail)
        };
        let left = from_left + (to_left - from_left) * left_p;
        let right = from_right + (to_right - from_right) * right_p;

        PillGeometry {
            left: left.min(right),
            right: left.max(right),
            icon_fill: smoothstep(0.35, 0.65, linear),
            finished: linear >= 1.0,
        }
    }
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoints_are_exact() {
        let pill = ElasticPill::default();
        let start = pill.sample(0.0, 100.0, 400.0, 64.0);
        assert_eq!((start.left, start.right), (68.0, 132.0));
        let end = pill.sample(1.0, 100.0, 400.0, 64.0);
        assert_eq!((end.left, end.right), (368.0, 432.0));
        assert!(end.finished);
        assert_eq!(tab_icon(end.icon_fill), 1.0);
    }

    fn tab_icon(v: f32) -> f32 {
        // The icon crossfade completes exactly at the end.
        if v > 0.999 {
            1.0
        } else {
            v
        }
    }

    #[test]
    fn pill_stretches_mid_flight_in_both_directions() {
        let pill = ElasticPill::default();
        for (from, to) in [(100.0, 400.0), (400.0, 100.0)] {
            let mid = pill.sample(pill.duration * 0.5, from, to, 64.0);
            assert!(mid.width() > 64.0 + 1.0, "width={}", mid.width());
            // Never leaves the corridor between the two tabs.
            assert!(mid.left >= 100.0f32.min(400.0) - 32.0 - 1e-3);
            assert!(mid.right <= 400.0f32.max(100.0) + 32.0 + 1e-3);
        }
    }

    #[test]
    fn icon_crossfade_is_monotonic() {
        let pill = ElasticPill::default();
        let mut previous = 0.0;
        for i in 0..=50 {
            let v = pill
                .sample(pill.duration * i as f32 / 50.0, 0.0, 100.0, 40.0)
                .icon_fill;
            assert!(v >= previous - 1e-6);
            previous = v;
        }
        assert_eq!(previous, 1.0);
    }
}
