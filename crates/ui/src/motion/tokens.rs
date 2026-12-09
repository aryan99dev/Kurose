//! Motion tokens. All durations are seconds; distances are logical pixels.

pub mod duration {
    pub const MICRO: f32 = 0.10;
    pub const SMALL: f32 = 0.15;
    pub const STANDARD: f32 = 0.20;
    pub const MEDIUM: f32 = 0.30;
    pub const LARGE: f32 = 0.40;
    pub const HERO: f32 = 0.45;
    pub const SPLASH_EXIT: f32 = 0.20;
    /// Cover-art palette morph (Material You).
    pub const PALETTE: f32 = 0.35;
    /// Radial double-tap seek reveal.
    pub const SEEK_REVEAL: f32 = 0.80;
}

pub mod distance {
    /// SharedAxisX horizontal travel for tab changes.
    pub const SHARED_AXIS_X: f32 = 30.0;
    /// Staggered list entry translation.
    pub const STAGGER_Y: f32 = 8.0;
    /// SharedAxisZ starting scale for nested pages.
    pub const SHARED_AXIS_Z_SCALE: f32 = 0.92;
    /// Carousel side cards.
    pub const CAROUSEL_EDGE_SCALE: f32 = 0.94;
    pub const CAROUSEL_PARALLAX: f32 = 12.0;
    /// Hero banner scroll factor.
    pub const HERO_PARALLAX_FACTOR: f32 = 0.5;
}

pub mod stagger {
    pub const STEP: f32 = 0.030;
    pub const CAP: f32 = 0.300;
}

pub mod radius {
    pub const CARD: f32 = 16.0;
    pub const SHEET: f32 = 24.0;
}
