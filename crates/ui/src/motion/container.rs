use crate::geom::Rect;
use crate::motion::curve::Easing;
use crate::motion::tokens::duration;

/// Poster-card-to-details morph: rect, corner radius, artwork and background scrim.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContainerTransform {
    pub from: Rect,
    pub to: Rect,
    pub from_radius: f32,
    pub to_radius: f32,
    pub duration: f32,
    pub bounds_easing: Easing,
    pub scrim_easing: Easing,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContainerSample {
    pub rect: Rect,
    pub radius: f32,
    /// Opacity of the artwork while it is being re-cropped; dips slightly mid-flight.
    pub artwork_alpha: f32,
    /// Background crossfade behind the morph.
    pub scrim_alpha: f32,
    pub progress: f32,
    pub finished: bool,
}

impl ContainerTransform {
    pub fn new(from: Rect, to: Rect, from_radius: f32, to_radius: f32) -> Self {
        Self {
            from,
            to,
            from_radius,
            to_radius,
            duration: duration::HERO,
            bounds_easing: Easing::EMPHASIZED_DECELERATE,
            scrim_easing: Easing::STANDARD,
        }
    }

    pub fn sample(&self, elapsed: f32) -> ContainerSample {
        let linear = if self.duration <= f32::EPSILON {
            1.0
        } else {
            (elapsed / self.duration).clamp(0.0, 1.0)
        };
        let p = self.bounds_easing.sample(linear);
        let rect = self.from.lerp(self.to, p);
        let radius =
            rect.clamped_radius(self.from_radius + (self.to_radius - self.from_radius) * p);
        // Artwork fades down to 85% at the midpoint so the crop change reads as a
        // single object rather than a sliding picture.
        let dip = (linear * std::f32::consts::PI).sin() * 0.15;
        ContainerSample {
            rect,
            radius,
            artwork_alpha: 1.0 - dip,
            scrim_alpha: self.scrim_easing.sample(linear),
            progress: p,
            finished: linear >= 1.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn transform() -> ContainerTransform {
        ContainerTransform::new(
            Rect::new(40.0, 300.0, 120.0, 180.0),
            Rect::new(0.0, 0.0, 1280.0, 720.0),
            16.0,
            0.0,
        )
    }

    #[test]
    fn endpoints_match_cards() {
        let t = transform();
        let start = t.sample(0.0);
        assert_eq!(start.rect, t.from);
        assert_eq!(start.radius, 16.0);
        let end = t.sample(10.0);
        assert_eq!(end.rect, t.to);
        assert_eq!(end.radius, 0.0);
        assert!(end.finished);
        assert_eq!(end.scrim_alpha, 1.0);
    }

    #[test]
    fn radius_and_rect_stay_valid_mid_flight() {
        let t = transform();
        for i in 0..=100 {
            let s = t.sample(t.duration * i as f32 / 100.0);
            assert!(s.radius >= 0.0);
            assert!(s.radius <= s.rect.size.width.min(s.rect.size.height) / 2.0);
            assert!(s.artwork_alpha >= 0.84 && s.artwork_alpha <= 1.0);
        }
    }
}
