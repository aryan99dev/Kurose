//! Renderer-agnostic Kurose UI: design tokens, geometry and the motion engine.
//!
//! The crate never owns a clock. Callers pass elapsed seconds to pure samplers,
//! which makes every animation deterministic and unit-testable at 60 or 120 Hz.

pub mod error;
pub mod geom;
pub mod gpu;
pub mod motion;

pub use error::UiError;
pub use gpu::{probe as probe_gpu, GpuAdapter, GpuStatus};
pub use geom::{Point, Rect, Size};
pub use motion::{
    container::{ContainerSample, ContainerTransform},
    curve::{CubicBezier, Easing},
    fling::Fling,
    logo::LogoDraw,
    parallax::{CarouselFocus, HeroParallax},
    pill::ElasticPill,
    shared_axis::{SharedAxis, SharedAxisAxis, SharedAxisSample},
    shimmer::Shimmer,
    spring::{Spring, SpringSpec},
    stagger::Stagger,
    timeline::{Track, TrackSample},
    MotionPrefs,
};
