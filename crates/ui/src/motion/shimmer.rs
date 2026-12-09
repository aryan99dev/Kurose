/// Diagonal gradient sweep for skeletons.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shimmer {
    pub period: f32,
    /// Gradient width as a fraction of the element's diagonal.
    pub band_width: f32,
    pub angle_degrees: f32,
}

impl Default for Shimmer {
    fn default() -> Self {
        Self {
            period: 1.6,
            band_width: 0.35,
            angle_degrees: 20.0,
        }
    }
}

impl Shimmer {
    /// Sawtooth phase in 0..1.
    pub fn phase(&self, elapsed: f32) -> f32 {
        if self.period <= f32::EPSILON {
            return 1.0;
        }
        let p = (elapsed.max(0.0) / self.period).fract();
        p
    }

    /// Gradient centre along the travel axis, from -band to 1+band so the sweep
    /// enters and leaves cleanly.
    pub fn sweep(&self, elapsed: f32) -> f32 {
        -self.band_width + self.phase(elapsed) * (1.0 + 2.0 * self.band_width)
    }

    /// Intensity at a normalized position along the sweep axis.
    pub fn intensity(&self, elapsed: f32, position: f32) -> f32 {
        let centre = self.sweep(elapsed);
        let d = ((position - centre) / self.band_width.max(1e-3)).abs();
        (1.0 - d).clamp(0.0, 1.0)
    }

    /// Skeletons loop until data arrives, so this is always false.
    pub fn finished(&self, _elapsed: f32) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phase_wraps() {
        let shimmer = Shimmer::default();
        assert!((shimmer.phase(0.0)).abs() < 1e-6);
        assert!((shimmer.phase(shimmer.period) - 0.0).abs() < 1e-5);
        let p = shimmer.phase(shimmer.period * 0.5);
        assert!((p - 0.5).abs() < 1e-4);
    }

    #[test]
    fn sweep_travels_across_the_element() {
        let shimmer = Shimmer::default();
        let start = shimmer.sweep(0.0);
        let mid = shimmer.sweep(shimmer.period * 0.5);
        assert!(start < 0.0);
        assert!(mid > start);
        assert!(shimmer.intensity(shimmer.period * 0.5, mid) > 0.9);
        assert!(shimmer.intensity(shimmer.period * 0.5, 0.0).abs() < 0.5);
    }

    #[test]
    fn intensity_stays_in_range() {
        let shimmer = Shimmer::default();
        for i in 0..200 {
            let t = i as f32 * 0.03;
            for j in 0..10 {
                let v = shimmer.intensity(t, j as f32 / 9.0);
                assert!((0.0..=1.0).contains(&v));
            }
        }
    }
}
