use crate::error::UiError;

const SUBSTEP: f32 = 1.0 / 240.0;
const REST_DISPLACEMENT: f32 = 5e-4;
const REST_VELOCITY: f32 = 5e-3;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpringSpec {
    pub stiffness: f32,
    pub damping_ratio: f32,
    pub mass: f32,
}

impl SpringSpec {
    pub fn new(stiffness: f32, damping_ratio: f32, mass: f32) -> Result<Self, UiError> {
        if !stiffness.is_finite()
            || !damping_ratio.is_finite()
            || !mass.is_finite()
            || stiffness <= 0.0
            || damping_ratio <= 0.0
            || mass <= 0.0
        {
            return Err(UiError::InvalidSpring {
                stiffness,
                mass,
                ratio: damping_ratio,
            });
        }
        Ok(Self {
            stiffness,
            damping_ratio,
            mass,
        })
    }

    pub fn critically_damped(stiffness: f32) -> Result<Self, UiError> {
        Self::new(stiffness, 1.0, 1.0)
    }

    pub fn underdamped(stiffness: f32, damping_ratio: f32) -> Result<Self, UiError> {
        if !(0.0..1.0).contains(&damping_ratio) {
            return Err(UiError::InvalidSpring {
                stiffness,
                mass: 1.0,
                ratio: damping_ratio,
            });
        }
        Self::new(stiffness, damping_ratio, 1.0)
    }

    fn damping(self) -> f32 {
        2.0 * self.damping_ratio * (self.stiffness * self.mass).sqrt()
    }
}

impl Default for SpringSpec {
    fn default() -> Self {
        Self {
            stiffness: 340.0,
            damping_ratio: 0.9,
            mass: 1.0,
        }
    }
}

/// An integrated spring toward a target. Time is advanced explicitly.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring {
    spec: SpringSpec,
    value: f32,
    velocity: f32,
    target: f32,
}

impl Spring {
    pub fn new(spec: SpringSpec, initial: f32) -> Self {
        Self {
            spec,
            value: initial,
            velocity: 0.0,
            target: initial,
        }
    }

    pub fn value(&self) -> f32 {
        self.value
    }

    pub fn velocity(&self) -> f32 {
        self.velocity
    }

    pub fn target(&self) -> f32 {
        self.target
    }

    /// Retarget without resetting velocity, preserving momentum.
    pub fn set_target(&mut self, target: f32) {
        self.target = target;
    }

    pub fn jump_to(&mut self, value: f32) {
        self.value = value;
        self.target = value;
        self.velocity = 0.0;
    }

    /// Advance by `dt` seconds. Returns the new value. Uses fixed 1/240 s substeps
    /// so behaviour does not depend on the frame rate.
    pub fn step(&mut self, dt: f32) -> f32 {
        if !dt.is_finite() || dt <= 0.0 {
            return self.value;
        }
        let dt = dt.min(0.1);
        let steps = (dt / SUBSTEP).ceil().max(1.0) as usize;
        let h = dt / steps as f32;
        let k = self.spec.stiffness;
        let c = self.spec.damping();
        let m = self.spec.mass;
        for _ in 0..steps {
            let acceleration = (k * (self.target - self.value) - c * self.velocity) / m;
            self.velocity += acceleration * h;
            self.value += self.velocity * h;
        }
        if !self.value.is_finite() || !self.velocity.is_finite() {
            // Defensive: a non-finite state must never reach the renderer.
            self.value = self.target;
            self.velocity = 0.0;
        }
        self.value
    }

    pub fn is_settled(&self) -> bool {
        (self.value - self.target).abs() < REST_DISPLACEMENT && self.velocity.abs() < REST_VELOCITY
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn critical_spring_settles_without_overshoot() {
        let spec = SpringSpec::critically_damped(200.0).unwrap();
        let mut spring = Spring::new(spec, 0.0);
        spring.set_target(1.0);
        let mut max = f32::MIN;
        let mut t = 0.0;
        while t < 3.0 {
            let v = spring.step(1.0 / 120.0);
            max = max.max(v);
            t += 1.0 / 120.0;
        }
        assert!(
            spring.is_settled(),
            "value={} vel={}",
            spring.value(),
            spring.velocity()
        );
        assert!(max <= 1.0001, "overshoot {max}");
        assert!((spring.value() - 1.0).abs() < 1e-3);
    }

    #[test]
    fn underdamped_spring_overshoots_then_settles() {
        let spec = SpringSpec::underdamped(180.0, 0.35).unwrap();
        let mut spring = Spring::new(spec, 0.0);
        spring.set_target(1.0);
        let mut max = f32::MIN;
        for _ in 0..720 {
            max = max.max(spring.step(1.0 / 240.0));
        }
        assert!(max > 1.01, "max={max}");
        assert!(spring.is_settled());
    }

    #[test]
    fn frame_rate_independence() {
        let run = |dt: f32, steps: usize| {
            let mut s = Spring::new(SpringSpec::critically_damped(150.0).unwrap(), 0.0);
            s.set_target(1.0);
            for _ in 0..steps {
                s.step(dt);
            }
            s.value()
        };
        let a = run(1.0 / 60.0, 60);
        let b = run(1.0 / 120.0, 120);
        assert!((a - b).abs() < 0.01, "60Hz={a} 120Hz={b}");
    }

    #[test]
    fn invalid_specs_rejected() {
        assert!(SpringSpec::new(0.0, 1.0, 1.0).is_err());
        assert!(SpringSpec::new(100.0, -0.1, 1.0).is_err());
        assert!(SpringSpec::new(f32::NAN, 1.0, 1.0).is_err());
        assert!(SpringSpec::underdamped(100.0, 1.0).is_err());
    }

    #[test]
    fn retarget_preserves_velocity() {
        let mut spring = Spring::new(SpringSpec::default(), 0.0);
        spring.set_target(1.0);
        spring.step(0.05);
        let v = spring.velocity();
        assert!(v > 0.0);
        spring.set_target(0.5);
        assert_eq!(spring.velocity(), v);
    }
}
