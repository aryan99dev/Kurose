//! Native preview shell for the splash, logo draw and palette morph.
//!
//! This is a framebuffer preview (minifb), not the final GPU renderer. It exists so the
//! motion/palette work can be run and inspected on Windows before the routed app shell.

use kurose_core::{palette::extract_palette, MaterialRoles, Rgb};
use kurose_ui::motion::{
    curve::CubicBezier,
    tokens::{duration, radius},
    MotionPrefs,
};
use minifb::{Key, Window, WindowOptions};

const LOGO_RGBA: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/logo_128.rgba"));
const LOGO_SIZE: usize = 128;
const WIDTH: usize = 960;
const HEIGHT: usize = 540;

pub fn run(reduced_motion: bool) -> Result<(), Box<dyn std::error::Error>> {
    let palette = extract_palette(LOGO_RGBA, 6)?;
    let fallback = Rgb::new(0xA8, 0xC7, 0xFA);
    let seeds: Vec<Rgb> = if palette.colors.is_empty() {
        vec![fallback]
    } else {
        palette.colors.iter().take(3).map(|c| c.rgb).collect()
    };

    let mut window = Window::new(
        "Kurose — Splash (preview)",
        WIDTH,
        HEIGHT,
        WindowOptions {
            resize: true,
            ..Default::default()
        },
    )?;
    window.set_target_fps(120);

    let prefs = MotionPrefs {
        reduced: reduced_motion,
        max_fps: 120,
    };
    let start = std::time::Instant::now();
    let mut buffer = vec![0u32; WIDTH * HEIGHT];

    while window.is_open() && !window.is_key_down(Key::Escape) {
        let (width, height) = window.get_size();
        if width == 0 || height == 0 {
            continue;
        }
        if buffer.len() != width * height {
            buffer.resize(width * height, 0);
        }
        let elapsed = start.elapsed().as_secs_f32();
        render(&mut buffer, width, height, elapsed, &prefs, &seeds);
        window.update_with_buffer(&buffer, width, height)?;
    }
    Ok(())
}

fn render(
    buffer: &mut [u32],
    width: usize,
    height: usize,
    elapsed: f32,
    prefs: &MotionPrefs,
    seeds: &[Rgb],
) {
    // ---- palette morph: rotate through two seeds every 4 s, 350 ms crossfade ----
    let cycle = 4.0f32;
    let index = (elapsed / cycle) as usize % seeds.len();
    let next = (index + 1) % seeds.len();
    let since = elapsed % cycle;
    let morph_duration = if prefs.reduced {
        0.1
    } else {
        duration::PALETTE
    };
    let morph_t = ((since - (cycle - morph_duration)) / morph_duration).clamp(0.0, 1.0);
    let roles_a = MaterialRoles::dark(seeds[index]);
    let roles_b = MaterialRoles::dark(seeds[next]);
    let roles = roles_a.lerp(roles_b, morph_t);

    let surface = parse(roles.surface, 0x12_12_16);
    let background = parse(roles.background, 0x0b_0b_0f);
    let primary = parse(roles.primary, 0xaa_cc_ff);
    let secondary = parse(roles.secondary, 0xc5_8a_f9);
    let tertiary = parse(roles.tertiary, 0xf2_8b_82);

    // ---- background gradient ----
    for y in 0..height {
        let t = y as f32 / (height.max(2) - 1) as f32;
        let color = mix(surface, background, (t * 0.85).clamp(0.0, 1.0));
        for x in 0..width {
            buffer[y * width + x] = color;
        }
    }

    // ---- logo: fade + scale in, then gentle breathing ----
    let enter = if prefs.reduced {
        (elapsed / 0.1).clamp(0.0, 1.0)
    } else {
        CubicBezier::EMPHASIZED_DECELERATE.sample((elapsed / 0.7).clamp(0.0, 1.0))
    };
    let breath = if prefs.reduced {
        0.0
    } else {
        (elapsed * 0.9).sin() * 0.012
    };
    let logo_size = (230.0 * (0.92 + 0.08 * enter + breath)) as usize;
    let logo_alpha = enter.clamp(0.0, 1.0);
    let cx = width as f32 * 0.5;
    let cy = height as f32 * 0.42;
    let left = (cx - logo_size as f32 / 2.0) as isize;
    let top = (cy - logo_size as f32 / 2.0) as isize;

    for dy in 0..logo_size {
        for dx in 0..logo_size {
            let x = left + dx as isize;
            let y = top + dy as isize;
            if x < 0 || y < 0 || x >= width as isize || y >= height as isize {
                continue;
            }
            let sx = dx * LOGO_SIZE / logo_size.max(1);
            let sy = dy * LOGO_SIZE / logo_size.max(1);
            let i = (sy.min(LOGO_SIZE - 1) * LOGO_SIZE + sx.min(LOGO_SIZE - 1)) * 4;
            let a = (LOGO_RGBA[i + 3] as f32 * logo_alpha) as u32;
            if a == 0 {
                continue;
            }
            let idx = y as usize * width + x as usize;
            // resvg pixmaps are premultiplied; composite premultiplied over dst.
            let sr = (LOGO_RGBA[i] as f32 * logo_alpha) as u32;
            let sg = (LOGO_RGBA[i + 1] as f32 * logo_alpha) as u32;
            let sb = (LOGO_RGBA[i + 2] as f32 * logo_alpha) as u32;
            let dst = buffer[idx];
            let inv = 255 - a;
            let r = (sr + ((dst >> 16) & 0xff) * inv / 255).min(255);
            let g = (sg + ((dst >> 8) & 0xff) * inv / 255).min(255);
            let b = (sb + (dst & 0xff) * inv / 255).min(255);
            buffer[idx] = (r << 16) | (g << 8) | b;
        }
    }

    // ---- shimmer sweep across the splash (disabled with reduced motion) ----
    if !prefs.reduced {
        let phase = (elapsed / 2.2).fract();
        let band_center = -0.3 + phase * 1.6;
        for y in 0..height {
            let yn = y as f32 / height as f32;
            for x in 0..width {
                let xn = x as f32 / width as f32;
                let with_angle = xn + yn * 0.35;
                let d = (with_angle - band_center).abs();
                if d < 0.06 {
                    let boost = ((1.0 - d / 0.06) * 16.0) as u32;
                    let idx = y * width + x;
                    let c = buffer[idx];
                    let r = (((c >> 16) & 0xff) + boost).min(255);
                    let g = (((c >> 8) & 0xff) + boost).min(255);
                    let b = ((c & 0xff) + boost).min(255);
                    buffer[idx] = (r << 16) | (g << 8) | b;
                }
            }
        }
    }

    // ---- loading bar ----
    let bar_width = (width as f32 * 0.24) as usize;
    let bar_height = 4usize;
    let bar_x = (width - bar_width) / 2;
    let bar_y = (height as f32 * 0.72) as usize;
    let progress = CubicBezier::STANDARD.sample((elapsed / 2.2).clamp(0.0, 1.0));
    let filled = (bar_width as f32 * progress) as usize;
    for y in 0..bar_height {
        for x in 0..bar_width {
            let color = if x < filled {
                primary
            } else {
                mix(surface, background, 0.35)
            };
            let idx = (bar_y + y).min(height - 1) * width + (bar_x + x).min(width - 1);
            buffer[idx] = color;
        }
    }

    // ---- Material role swatches ----
    let swatches = [primary, secondary, tertiary];
    let sw = 56usize;
    let gap = 10usize;
    let total = swatches.len() * sw + (swatches.len() - 1) * gap;
    let sx = (width - total) / 2;
    let sy = bar_y + 34;
    for (i, color) in swatches.iter().enumerate() {
        let x0 = sx + i * (sw + gap);
        for y in 0..radius::CARD as usize / 3 {
            for x in 0..sw {
                let idx = (sy + y).min(height - 1) * width + (x0 + x).min(width - 1);
                buffer[idx] = *color;
            }
        }
    }
}

fn parse(rgb: Rgb, fallback: u32) -> u32 {
    if rgb.r == 0 && rgb.g == 0 && rgb.b == 0 {
        fallback
    } else {
        ((rgb.r as u32) << 16) | ((rgb.g as u32) << 8) | rgb.b as u32
    }
}

fn mix(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let lerp =
        |sa: u32, sb: u32| -> u32 { (sa as f32 + (sb as f32 - sa as f32) * t).round() as u32 };
    (lerp((a >> 16) & 0xff, (b >> 16) & 0xff) << 16)
        | (lerp((a >> 8) & 0xff, (b >> 8) & 0xff) << 8)
        | lerp(a & 0xff, b & 0xff)
}
