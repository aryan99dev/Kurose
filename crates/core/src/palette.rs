//! Cover-art colour extraction and Material You role generation.
//!
//! All blending happens in OKLab, which is perceptually uniform enough that a
//! 350 ms morph between two cover palettes does not swing through muddy greys.

use crate::error::CoreError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub fn from_hex(hex: &str) -> Option<Self> {
        let hex = hex.trim().trim_start_matches('#');
        if hex.len() != 6 {
            return None;
        }
        let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
        Some(Self { r, g, b })
    }

    pub fn to_hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }

    fn to_linear(self) -> [f32; 3] {
        fn channel(c: u8) -> f32 {
            let c = c as f32 / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        }
        [channel(self.r), channel(self.g), channel(self.b)]
    }

    pub fn to_oklab(self) -> OkLab {
        let [r, g, b] = self.to_linear();
        let l = 0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_99 * b;
        let m = 0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b;
        let s = 0.088_302_46 * r + 0.281_718_84 * g + 0.629_978_7 * b;
        let (l_, m_, s_) = (l.cbrt(), m.cbrt(), s.cbrt());
        OkLab {
            l: 0.210_454_26 * l_ + 0.793_617_8 * m_ - 0.004_072_047 * s_,
            a: 1.977_998_5 * l_ - 2.428_592_2 * m_ + 0.450_593_7 * s_,
            b: 0.025_904_037 * l_ + 0.782_771_77 * m_ - 0.808_675_77 * s_,
        }
    }

    pub fn luminance(self) -> f32 {
        let [r, g, b] = self.to_linear();
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }
}

/// Perceptual colour with L in 0..=1 (0 = black, 1 = white).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OkLab {
    pub l: f32,
    pub a: f32,
    pub b: f32,
}

impl OkLab {
    pub const BLACK: Self = Self {
        l: 0.0,
        a: 0.0,
        b: 0.0,
    };
    pub const WHITE: Self = Self {
        l: 1.0,
        a: 0.0,
        b: 0.0,
    };

    pub fn chroma(self) -> f32 {
        (self.a * self.a + self.b * self.b).sqrt()
    }

    pub fn hue(self) -> f32 {
        self.b.atan2(self.a)
    }

    pub fn with_lightness(self, l: f32) -> Self {
        Self {
            l: l.clamp(0.0, 1.0),
            ..self
        }
    }

    pub fn with_chroma(self, c: f32) -> Self {
        let current = self.chroma();
        if current < 1e-6 {
            Self {
                a: 0.0,
                b: 0.0,
                ..self
            }
        } else {
            let scale = c.max(0.0) / current;
            Self {
                a: self.a * scale,
                b: self.b * scale,
                ..self
            }
        }
    }

    pub fn lerp(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self {
            l: self.l + (other.l - self.l) * t,
            a: self.a + (other.a - self.a) * t,
            b: self.b + (other.b - self.b) * t,
        }
    }

    pub fn to_rgb(self) -> Rgb {
        let l_ = self.l + 0.396_337_78 * self.a + 0.215_803_76 * self.b;
        let m_ = self.l - 0.105_561_346 * self.a - 0.063_854_17 * self.b;
        let s_ = self.l - 0.089_484_18 * self.a - 1.291_485_5 * self.b;
        let (l, m, s) = (l_ * l_ * l_, m_ * m_ * m_, s_ * s_ * s_);
        let r = 4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s;
        let g = -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s;
        let b = -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s;
        fn encode(c: f32) -> u8 {
            let c = c.clamp(0.0, 1.0);
            let v = if c <= 0.003_130_8 {
                12.92 * c
            } else {
                1.055 * c.powf(1.0 / 2.4) - 0.055
            };
            (v * 255.0).round().clamp(0.0, 255.0) as u8
        }
        Rgb::new(encode(r), encode(g), encode(b))
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaletteColor {
    pub rgb: Rgb,
    pub population: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExtractedPalette {
    pub dominant: Option<Rgb>,
    pub colors: Vec<PaletteColor>,
}

/// Extract up to `max_colors` distinct swatches from RGBA pixels.
///
/// Pixels with alpha < 128 are ignored. Quantisation uses a 5-bit-per-channel
/// histogram (32 768 bins); distinct swatches must be at least 0.10 apart in OKLab
/// so near-identical shades do not consume palette slots.
pub fn extract_palette(rgba: &[u8], max_colors: usize) -> Result<ExtractedPalette, CoreError> {
    if rgba.len() % 4 != 0 {
        return Err(CoreError::InvalidPixelFormat(rgba.len()));
    }
    if max_colors == 0 || rgba.is_empty() {
        return Ok(ExtractedPalette {
            dominant: None,
            colors: Vec::new(),
        });
    }

    let mut bins = vec![Bin::default(); 32 * 32 * 32];
    let mut total = 0u32;
    for px in rgba.chunks_exact(4) {
        if px[3] < 128 {
            continue;
        }
        let key = (((px[0] >> 3) as usize) << 10)
            | (((px[1] >> 3) as usize) << 5)
            | ((px[2] >> 3) as usize);
        let bin = &mut bins[key];
        bin.count += 1;
        bin.r += px[0] as u64;
        bin.g += px[1] as u64;
        bin.b += px[2] as u64;
        total += 1;
    }
    if total == 0 {
        return Ok(ExtractedPalette {
            dominant: None,
            colors: Vec::new(),
        });
    }

    let mut candidates: Vec<PaletteColor> = bins
        .iter()
        .filter(|b| b.count > 0)
        .map(|b| {
            let c = b.count as u64;
            PaletteColor {
                rgb: Rgb::new((b.r / c) as u8, (b.g / c) as u8, (b.b / c) as u8),
                population: b.count as f32 / total as f32,
            }
        })
        .collect();
    candidates.sort_by(|a, b| {
        b.population
            .partial_cmp(&a.population)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut colors: Vec<PaletteColor> = Vec::with_capacity(max_colors);
    for candidate in candidates {
        if colors.len() >= max_colors {
            break;
        }
        let lab = candidate.rgb.to_oklab();
        let too_close = colors.iter().any(|existing| {
            let other = existing.rgb.to_oklab();
            (lab.l - other.l).powi(2) + (lab.a - other.a).powi(2) + (lab.b - other.b).powi(2) < 0.01
        });
        if !too_close {
            colors.push(candidate);
        }
    }

    Ok(ExtractedPalette {
        dominant: colors.first().map(|c| c.rgb),
        colors,
    })
}

#[derive(Clone, Copy, Default)]
struct Bin {
    count: u32,
    r: u64,
    g: u64,
    b: u64,
}

/// Material You roles generated from a seed colour. Values are perceptual tones
/// (OKLab L) rather than Material's exact tonal palette, so they interpolate well.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MaterialRoles {
    pub primary: Rgb,
    pub on_primary: Rgb,
    pub primary_container: Rgb,
    pub on_primary_container: Rgb,
    pub secondary: Rgb,
    pub tertiary: Rgb,
    pub surface: Rgb,
    pub surface_variant: Rgb,
    pub on_surface: Rgb,
    pub on_surface_variant: Rgb,
    pub outline: Rgb,
    pub background: Rgb,
    pub is_dark: bool,
}

impl MaterialRoles {
    pub fn light(seed: Rgb) -> Self {
        Self::from_seed(seed, false)
    }

    pub fn dark(seed: Rgb) -> Self {
        Self::from_seed(seed, true)
    }

    fn from_seed(seed: Rgb, is_dark: bool) -> Self {
        let base = seed.to_oklab();
        let hue = base.hue();
        let chroma = base.chroma().clamp(0.04, 0.20);

        let role = |l: f32, c: f32, hue_shift: f32| -> Rgb {
            OkLab {
                l,
                a: c * (hue + hue_shift).cos(),
                b: c * (hue + hue_shift).sin(),
            }
            .to_rgb()
        };

        if is_dark {
            let surface = role(0.16, 0.012, 0.0);
            Self {
                primary: role(0.72, chroma * 0.75, 0.0),
                on_primary: role(0.18, chroma * 0.30, 0.0),
                primary_container: role(0.32, chroma * 0.55, 0.0),
                on_primary_container: role(0.92, chroma * 0.25, 0.0),
                secondary: role(0.70, chroma * 0.35, 0.6),
                tertiary: role(0.72, chroma * 0.45, -0.8),
                surface,
                surface_variant: role(0.24, 0.014, 0.0),
                on_surface: role(0.94, 0.01, 0.0),
                on_surface_variant: role(0.78, 0.015, 0.0),
                outline: role(0.52, 0.02, 0.0),
                background: surface,
                is_dark,
            }
        } else {
            let surface = role(0.98, 0.008, 0.0);
            Self {
                primary: role(0.48, chroma, 0.0),
                on_primary: role(0.99, 0.01, 0.0),
                primary_container: role(0.88, chroma * 0.30, 0.0),
                on_primary_container: role(0.28, chroma * 0.60, 0.0),
                secondary: role(0.50, chroma * 0.40, 0.6),
                tertiary: role(0.50, chroma * 0.50, -0.8),
                surface,
                surface_variant: role(0.92, 0.014, 0.0),
                on_surface: role(0.20, 0.012, 0.0),
                on_surface_variant: role(0.38, 0.018, 0.0),
                outline: role(0.55, 0.02, 0.0),
                background: surface,
                is_dark,
            }
        }
    }

    /// Interpolate every role in OKLab. Used for the 350 ms cover-art morph.
    pub fn lerp(self, other: Self, t: f32) -> Self {
        let mix = |a: Rgb, b: Rgb| a.to_oklab().lerp(b.to_oklab(), t).to_rgb();
        Self {
            primary: mix(self.primary, other.primary),
            on_primary: mix(self.on_primary, other.on_primary),
            primary_container: mix(self.primary_container, other.primary_container),
            on_primary_container: mix(self.on_primary_container, other.on_primary_container),
            secondary: mix(self.secondary, other.secondary),
            tertiary: mix(self.tertiary, other.tertiary),
            surface: mix(self.surface, other.surface),
            surface_variant: mix(self.surface_variant, other.surface_variant),
            on_surface: mix(self.on_surface, other.on_surface),
            on_surface_variant: mix(self.on_surface_variant, other.on_surface_variant),
            outline: mix(self.outline, other.outline),
            background: mix(self.background, other.background),
            is_dark: if t < 0.5 { self.is_dark } else { other.is_dark },
        }
    }

    /// Roles as hex strings, for the settings/debug view and tests.
    pub fn to_hex_list(self) -> [String; 12] {
        [
            self.primary.to_hex(),
            self.on_primary.to_hex(),
            self.primary_container.to_hex(),
            self.on_primary_container.to_hex(),
            self.secondary.to_hex(),
            self.tertiary.to_hex(),
            self.surface.to_hex(),
            self.surface_variant.to_hex(),
            self.on_surface.to_hex(),
            self.on_surface_variant.to_hex(),
            self.outline.to_hex(),
            self.background.to_hex(),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(w: usize, h: usize, c: [u8; 4]) -> Vec<u8> {
        c.iter().copied().cycle().take(w * h * 4).collect()
    }

    #[test]
    fn hex_roundtrip() {
        assert_eq!(Rgb::from_hex("#A8C7FA"), Some(Rgb::new(0xA8, 0xC7, 0xFA)));
        assert_eq!(Rgb::from_hex("a8c7fa").unwrap().to_hex(), "#a8c7fa");
        assert!(Rgb::from_hex("nope").is_none());
    }

    #[test]
    fn oklab_roundtrip_is_accurate() {
        for color in [
            Rgb::new(10, 20, 30),
            Rgb::new(168, 199, 250),
            Rgb::new(255, 0, 0),
            Rgb::new(250, 250, 250),
        ] {
            let back = color.to_oklab().to_rgb();
            assert!(
                (back.r as i32 - color.r as i32).abs() <= 2,
                "{color:?} -> {back:?}"
            );
            assert!(
                (back.g as i32 - color.g as i32).abs() <= 2,
                "{color:?} -> {back:?}"
            );
            assert!(
                (back.b as i32 - color.b as i32).abs() <= 2,
                "{color:?} -> {back:?}"
            );
        }
    }

    #[test]
    fn dominant_colour_wins() {
        // 75% crimson, 25% blue.
        let mut px = Vec::new();
        for i in 0..10_000 {
            if i % 4 == 0 {
                px.extend_from_slice(&[0, 0, 255, 255]);
            } else {
                px.extend_from_slice(&[220, 20, 60, 255]);
            }
        }
        let palette = extract_palette(&px, 4).unwrap();
        let dominant = palette.dominant.unwrap();
        assert!(dominant.r > 180 && dominant.g < 80, "got {dominant:?}");
        assert!(palette.colors.len() >= 2);
        assert!((palette.colors.iter().map(|c| c.population).sum::<f32>() - 1.0).abs() < 1e-4);
    }

    #[test]
    fn transparent_pixels_are_ignored() {
        let px = solid(4, 4, [0, 0, 0, 0]);
        let palette = extract_palette(&px, 3).unwrap();
        assert!(palette.dominant.is_none());
    }

    #[test]
    fn distinct_swatch_limit_respected() {
        let mut px = Vec::new();
        for (i, c) in [[255u8, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 0]]
            .iter()
            .enumerate()
        {
            for _ in 0..(100 - i) {
                px.extend_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
        let palette = extract_palette(&px, 3).unwrap();
        assert_eq!(palette.colors.len(), 3);
    }

    #[test]
    fn roles_have_usable_contrast() {
        let seed = Rgb::new(197, 138, 249);
        for roles in [MaterialRoles::light(seed), MaterialRoles::dark(seed)] {
            let dl = (roles.on_surface.luminance() - roles.surface.luminance()).abs();
            assert!(dl > 0.5, "contrast too low: {roles:?}");
        }
    }

    #[test]
    fn palette_lerp_midpoint_is_perceptual() {
        let mid = OkLab::BLACK.lerp(OkLab::WHITE, 0.5);
        assert!((mid.l - 0.5).abs() < 0.01, "L={}", mid.l);
        // Halfway between two colours is perceptually halfway, not gamma-space halfway.
        let red = Rgb::new(255, 0, 0);
        let blue = Rgb::new(0, 0, 255);
        let mixed = red.to_oklab().lerp(blue.to_oklab(), 0.5).to_rgb();
        assert!(mixed.r > 100 && mixed.b > 100, "got {mixed:?}");
    }
}
