/// Exponential velocity decay used for scroll flings and carousel snap.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fling {
    velocity: f32,
    friction: f32,
}

impl Fling {
    /// `friction` is per-second decay (typical 3.5..6.0).
    pub fn new(velocity: f32, friction: f32) -> Self {
        Self {
            velocity,
            friction: friction.max(0.1),
        }
    }

    pub fn velocity_at(&self, t: f32) -> f32 {
        if t <= 0.0 {
            return self.velocity;
        }
        self.velocity * (-self.friction * t).exp()
    }

    /// Analytically integrated distance travelled: v0/f * (1 - e^(-f t)).
    pub fn distance_at(&self, t: f32) -> f32 {
        if t <= 0.0 {
            return 0.0;
        }
        (self.velocity / self.friction) * (1.0 - (-self.friction * t).exp())
    }

    /// Time until speed falls below `threshold` (seconds, capped at 10).
    pub fn duration(&self, threshold: f32) -> f32 {
        if self.velocity.abs() <= threshold || threshold <= 0.0 {
            return 0.0;
        }
        ((self.velocity.abs() / threshold).ln() / self.friction).clamp(0.0, 10.0)
    }

    pub fn is_stopped(&self, t: f32, threshold: f32) -> bool {
        self.velocity_at(t).abs() <= threshold
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distance_is_monotonic_and_bounded() {
        let fling = Fling::new(2000.0, 4.0);
        let mut previous = 0.0;
        for i in 0..=100 {
            let d = fling.distance_at(i as f32 / 10.0);
            assert!(d >= previous - 1e-3);
            previous = d;
        }
        assert!(previous <= 2000.0 / 4.0 + 1e-3);
    }

    #[test]
    fn velocity_decays_to_threshold() {
        let fling = Fling::new(-1500.0, 5.0);
        let duration = fling.duration(20.0);
        assert!(duration > 0.0 && duration < 10.0);
        assert!((fling.velocity_at(duration).abs() - 20.0).abs() < 0.1);
        assert!(fling.distance_at(duration) < 0.0);
    }

    #[test]
    fn zero_velocity_never_moves() {
        let fling = Fling::new(0.0, 4.0);
        assert_eq!(fling.distance_at(5.0), 0.0);
        assert_eq!(fling.duration(10.0), 0.0);
    }
}
