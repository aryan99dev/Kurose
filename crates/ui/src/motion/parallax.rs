use crate::motion::tokens::distance;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeroSample {
    /// Banner translation; moves at 0.5× the scroll.
    pub banner_offset_y: f32,
    /// 0 = expanded, 1 = collapsed into the top bar.
    pub collapse: f32,
    pub blur_radius: f32,
    pub scrim_alpha: f32,
    pub title_scale: f32,
    /// 0 = floating actions, 1 = docked frosted bar.
    pub dock_progress: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeroParallax {
    pub header_height: f32,
    pub parallax_factor: f32,
    pub max_blur: f32,
    pub max_scrim: f32,
    pub collapse_distance: f32,
}

impl Default for HeroParallax {
    fn default() -> Self {
        Self {
            header_height: 360.0,
            parallax_factor: distance::HERO_PARALLAX_FACTOR,
            max_blur: 24.0,
            max_scrim: 0.55,
            collapse_distance: 240.0,
        }
    }
}

impl HeroParallax {
    pub fn sample(&self, scroll: f32) -> HeroSample {
        let scroll = scroll.max(0.0);
        let collapse = if self.collapse_distance <= f32::EPSILON {
            1.0
        } else {
            (scroll / self.collapse_distance).clamp(0.0, 1.0)
        };
        // Blur ramps late so the artwork stays legible while expanding.
        let eased = collapse * collapse;
        HeroSample {
            banner_offset_y: scroll * self.parallax_factor,
            collapse,
            blur_radius: self.max_blur * eased,
            scrim_alpha: self.max_scrim * eased,
            title_scale: 1.0 - 0.15 * collapse,
            dock_progress: smoothstep(0.65, 1.0, collapse),
        }
    }

    /// Height of the sticky bar for a given collapse.
    pub fn sticky_bar_height(&self, scroll: f32) -> f32 {
        let s = self.sample(scroll);
        64.0 + (120.0 - 64.0) * (1.0 - s.collapse)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CarouselSample {
    pub scale: f32,
    pub offset_x: f32,
    pub alpha: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CarouselFocus {
    pub min_scale: f32,
    pub parallax: f32,
}

impl Default for CarouselFocus {
    fn default() -> Self {
        Self {
            min_scale: distance::CAROUSEL_EDGE_SCALE,
            parallax: distance::CAROUSEL_PARALLAX,
        }
    }
}

impl CarouselFocus {
    /// `normalized_distance` is 0 at the viewport centre and 1 at the edge.
    pub fn sample(&self, normalized_distance: f32) -> CarouselSample {
        let d = normalized_distance.abs().clamp(0.0, 1.0);
        let scale = 1.0 + (self.min_scale - 1.0) * d;
        CarouselSample {
            scale,
            offset_x: -self.parallax * d,
            alpha: 1.0 - 0.25 * d * d,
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
    fn hero_is_expanded_at_top() {
        let hero = HeroParallax::default();
        let s = hero.sample(0.0);
        assert_eq!(s.collapse, 0.0);
        assert_eq!(s.blur_radius, 0.0);
        assert_eq!(s.title_scale, 1.0);
        assert_eq!(s.banner_offset_y, 0.0);
    }

    #[test]
    fn hero_fully_collapses_after_distance() {
        let hero = HeroParallax::default();
        let s = hero.sample(1000.0);
        assert_eq!(s.collapse, 1.0);
        assert_eq!(s.blur_radius, hero.max_blur);
        assert_eq!(s.scrim_alpha, hero.max_scrim);
        assert_eq!(s.dock_progress, 1.0);
        assert_eq!(s.banner_offset_y, 500.0);
    }

    #[test]
    fn parallax_is_half_speed() {
        let hero = HeroParallax::default();
        let s = hero.sample(80.0);
        assert!((s.banner_offset_y - 40.0).abs() < 1e-6);
    }

    #[test]
    fn carousel_edges_shrink() {
        let focus = CarouselFocus::default();
        assert_eq!(focus.sample(0.0).scale, 1.0);
        assert!((focus.sample(1.0).scale - 0.94).abs() < 1e-6);
        assert!(focus.sample(1.0).scale < focus.sample(0.5).scale);
        assert!(focus.sample(2.0).scale >= 0.94);
    }
}
