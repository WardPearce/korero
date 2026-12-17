//! Preparing profile pictures for upload, and decoding them for display.
//!
//! Servers take a PNG of at most 192 pixels per side and 192 KiB (`docs/protocol.md`).

use std::io::Cursor;
use std::path::Path;
use std::sync::Arc;

use gpui::RenderImage;
use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat};

pub const MAX_SIDE: u32 = 192;
pub const MAX_BYTES: usize = 192 * 1024;
/// The largest file accepted before scaling, as in the web client.
const MAX_FILE: u64 = 10 * 1024 * 1024;

/// Reads a PNG, JPEG or WebP file and turns it into an upload-ready PNG.
pub fn prepare(path: &Path) -> Result<Vec<u8>, String> {
    let size = std::fs::metadata(path).map_err(|_| "Couldn’t read that file.".to_string())?.len();
    if size > MAX_FILE {
        return Err("Choose a PNG, JPEG or WebP picture up to 10 MiB.".into());
    }
    let bytes = std::fs::read(path).map_err(|_| "Couldn’t read that file.".to_string())?;
    let image = image::load_from_memory(&bytes).map_err(|_| "Choose a PNG, JPEG or WebP picture.".to_string())?;
    encode_square(image)
}

/// Crops to a centred square, scales down to [`MAX_SIDE`] and encodes as PNG, shrinking further
/// if the file is still too large.
pub fn encode_square(image: DynamicImage) -> Result<Vec<u8>, String> {
    let side = image.width().min(image.height());
    if side == 0 {
        return Err("That picture is empty.".into());
    }
    let square = image.crop_imm((image.width() - side) / 2, (image.height() - side) / 2, side, side);
    let mut target = side.min(MAX_SIDE);
    loop {
        let scaled = if target == side { square.clone() } else { square.resize_exact(target, target, FilterType::Lanczos3) };
        let mut png = Vec::new();
        DynamicImage::ImageRgba8(scaled.into_rgba8()).write_to(&mut Cursor::new(&mut png), ImageFormat::Png).map_err(|e| e.to_string())?;
        if png.len() <= MAX_BYTES {
            return Ok(png);
        }
        if target <= 32 {
            return Err("That picture is too detailed to upload.".into());
        }
        target = target * 3 / 4;
    }
}

/// Decodes a picture for GPUI.
pub fn decode(bytes: &[u8]) -> Result<Arc<RenderImage>, String> {
    let pixels = image::load_from_memory(bytes).map_err(|e| e.to_string())?.into_rgba8();
    Ok(render_rgba(pixels))
}

pub(crate) fn render_rgba(mut pixels: image::RgbaImage) -> Arc<RenderImage> {
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    Arc::new(RenderImage::new([image::Frame::new(pixels)]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crops_and_scales_to_the_server_limit() {
        let image = DynamicImage::ImageRgba8(image::RgbaImage::from_fn(640, 400, |x, y| image::Rgba([(x % 256) as u8, (y % 256) as u8, 90, 255])));
        let png = encode_square(image).unwrap();
        assert!(png.len() <= MAX_BYTES);
        let decoded = image::load_from_memory(&png).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (MAX_SIDE, MAX_SIDE));
        assert!(decode(&png).is_ok());
    }

    #[test]
    fn keeps_small_pictures_small() {
        let image = DynamicImage::ImageRgba8(image::RgbaImage::new(64, 80));
        let decoded = image::load_from_memory(&encode_square(image).unwrap()).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (64, 64));
    }
}
