use thiserror::Error;

#[derive(Debug, Error, PartialEq)]
pub enum UiError {
    #[error("cubic-bezier control x values must be in 0..=1, got x1={x1}, x2={x2}")]
    InvalidBezier { x1: f32, x2: f32 },

    #[error("spring parameters must be finite and positive (stiffness={stiffness}, mass={mass}, ratio={ratio})")]
    InvalidSpring {
        stiffness: f32,
        mass: f32,
        ratio: f32,
    },

    #[error("motion sample is not finite")]
    NonFinite,

    #[error("no GPU adapter is available")]
    NoGpuAdapter,
}
