//! Render `assets/logo.svg` into multi-resolution PNGs, a Windows `.ico`, and a raw
//! RGBA bitmap used by the runtime window icon and splash.
//!
//! No `rc.exe` is required, so the build works on machines without the Windows SDK
//! resource compiler. The `.ico` is emitted to `OUT_DIR` for the installer/tray.

use std::fs;
use std::path::PathBuf;

const SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];

fn main() {
    if let Err(error) = run() {
        panic!("icon pipeline failed: {error}");
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR")?);
    let svg_path = manifest_dir.join("..").join("assets").join("logo.svg");
    println!("cargo:rerun-if-changed={}", svg_path.display());
    let svg = fs::read_to_string(&svg_path)?;
    let out_dir = PathBuf::from(std::env::var("OUT_DIR")?);
    let icons_dir = out_dir.join("icons");
    fs::create_dir_all(&icons_dir)?;

    let tree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default())?;
    let mut icon_dir = ico::IconDir::new(ico::ResourceType::Icon);

    for size in SIZES {
        let rgba = render(&tree, size)?;
        let png_path = icons_dir.join(format!("kurose-{size}.png"));
        write_png(&png_path, size, &rgba)?;
        if size >= 16 {
            let image = ico::IconImage::from_rgba_data(size, size, rgba.clone());
            icon_dir.add_entry(ico::IconDirEntry::encode_as_png(&image)?);
        }
        if size == 128 {
            fs::write(out_dir.join("logo_128.rgba"), &rgba)?;
        }
    }

    let ico_path = out_dir.join("kurose.ico");
    let mut file = fs::File::create(&ico_path)?;
    icon_dir.write(&mut file)?;

    println!("cargo:rustc-env=KUROSE_ICO={}", ico_path.display());
    println!("cargo:rustc-env=KUROSE_ICON_DIR={}", icons_dir.display());
    Ok(())
}

fn render(tree: &resvg::usvg::Tree, size: u32) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size)
        .ok_or_else(|| format!("cannot allocate {size}x{size} pixmap"))?;
    let scale = size as f32 / 128.0;
    resvg::render(
        tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    Ok(pixmap.take().to_vec())
}

fn write_png(
    path: &std::path::Path,
    size: u32,
    rgba: &[u8],
) -> Result<(), Box<dyn std::error::Error>> {
    let file = fs::File::create(path)?;
    let writer = std::io::BufWriter::new(file);
    let mut encoder = png::Encoder::new(writer, size, size);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut png_writer = encoder.write_header()?;
    png_writer.write_image_data(rgba)?;
    Ok(())
}
