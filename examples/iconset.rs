//! Writes the app's icon as the PNG files that macOS's `iconutil` takes.
//! Used by packaging/app.sh: `cargo run --example iconset -- <folder>.iconset`
use claudible::menubar::icon::tile_rgba;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = PathBuf::from(std::env::args().nth(1).ok_or("give me a folder")?);
    std::fs::create_dir_all(&dir)?;
    for points in [16, 32, 128, 256, 512] {
        for (scale, suffix) in [(1, ""), (2, "@2x")] {
            let pixels = points * scale;
            let name = format!("icon_{points}x{points}{suffix}.png");
            let mut png = png::Encoder::new(std::fs::File::create(dir.join(name))?, pixels, pixels);
            png.set_color(png::ColorType::Rgba);
            png.set_depth(png::BitDepth::Eight);
            png.write_header()?.write_image_data(&tile_rgba(pixels))?;
        }
    }
    Ok(())
}
