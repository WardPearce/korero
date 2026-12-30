//! Preparing profile pictures for upload, and decoding them for display.
//!
//! Servers take a PNG of at most 192 pixels per side and 192 KiB (`docs/protocol.md`).

use crate::i18n::t;
use std::fs::File;
use std::io::{Cursor, Read};
use std::path::Path;
use std::sync::Arc;

use gpui::RenderImage;
use image::imageops::FilterType;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader};

pub const MAX_SIDE: u32 = 192;
pub const MAX_BYTES: usize = 192 * 1024;
/// The largest file accepted before scaling, as in the web client.
const MAX_FILE: u64 = 10 * 1024 * 1024;
const PREVIEW_SIDE: u32 = 1536;
pub const MAX_ZOOM: u32 = 400;

#[derive(Clone)]
pub struct PictureCrop {
    source: Arc<DynamicImage>,
    pub preview: Arc<RenderImage>,
    center: (f32, f32),
    zoom: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub struct CropRegion {
    pub x: u32,
    pub y: u32,
    pub side: u32,
}

impl PictureCrop {
    pub fn open(path: &Path) -> Result<Self, String> {
        let read_error = |_| t("native.state.picture.couldntReadThatFile").to_owned();
        let file = File::open(path).map_err(read_error)?;
        let mut bytes = Vec::new();
        file.take(MAX_FILE + 1).read_to_end(&mut bytes).map_err(read_error)?;
        if bytes.len() as u64 > MAX_FILE {
            return Err(t("native.state.picture.choosePngJpegOrWebp").into());
        }
        let image_error = |_| t("native.state.picture.choosePngJpegOrWebp2").to_owned();
        let reader = ImageReader::new(Cursor::new(&bytes)).with_guessed_format().map_err(read_error)?;
        if !matches!(reader.format(), Some(ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP)) {
            return Err(t("native.state.picture.choosePngJpegOrWebp2").into());
        }
        let mut decoder = reader.into_decoder().map_err(image_error)?;
        if image::Limits::default().max_alloc.is_some_and(|limit| decoder.total_bytes() > limit) {
            return Err(t("native.state.picture.thatPictureIsTooLarge").into());
        }
        let orientation = decoder.orientation().map_err(image_error)?;
        let mut image = DynamicImage::from_decoder(decoder).map_err(image_error)?;
        image.apply_orientation(orientation);
        Self::new(image)
    }

    fn new(source: DynamicImage) -> Result<Self, String> {
        let (width, height) = (source.width(), source.height());
        if width == 0 || height == 0 {
            return Err(t("native.state.picture.thatPictureIsEmpty").into());
        }
        let pixels = if width.max(height) > PREVIEW_SIDE {
            source.resize(PREVIEW_SIDE, PREVIEW_SIDE, FilterType::Triangle).into_rgba8()
        } else {
            source.to_rgba8()
        };
        Ok(Self {
            source: Arc::new(source),
            preview: render_rgba(pixels),
            center: (width as f32 / 2., height as f32 / 2.),
            zoom: 100,
        })
    }

    pub fn dimensions(&self) -> (u32, u32) {
        (self.source.width(), self.source.height())
    }

    pub fn zoom(&self) -> u32 {
        self.zoom
    }

    pub fn set_zoom(&mut self, zoom: u32) {
        self.zoom = zoom.clamp(100, MAX_ZOOM);
        self.clamp_center();
    }

    /// Moves the picture by a fraction of the preview's width and height.
    pub fn pan(&mut self, x: f32, y: f32) {
        let side = self.side() as f32;
        self.center.0 -= x * side;
        self.center.1 -= y * side;
        self.clamp_center();
    }

    pub fn reset(&mut self) {
        let (width, height) = self.dimensions();
        self.center = (width as f32 / 2., height as f32 / 2.);
        self.zoom = 100;
    }

    fn side(&self) -> u32 {
        let (width, height) = self.dimensions();
        (width.min(height) as f32 * 100. / self.zoom as f32).round().max(1.) as u32
    }

    fn clamp_center(&mut self) {
        let (width, height) = self.dimensions();
        let half = self.side() as f32 / 2.;
        self.center.0 = self.center.0.clamp(half, width as f32 - half);
        self.center.1 = self.center.1.clamp(half, height as f32 - half);
    }

    /// Source pixel coordinates used by both the preview and the PNG encoder.
    pub fn region(&self) -> CropRegion {
        let side = self.side();
        let half = side as f32 / 2.;
        CropRegion {
            x: (self.center.0 - half).floor() as u32,
            y: (self.center.1 - half).floor() as u32,
            side,
        }
    }

    pub fn encode(&self) -> Result<Vec<u8>, String> {
        let CropRegion { x, y, side } = self.region();
        encode_square(self.source.crop_imm(x, y, side, side))
    }
}

/// Scales the selected square down to the upload limit.
fn encode_square(square: DynamicImage) -> Result<Vec<u8>, String> {
    let side = square.width();
    let mut target = side.min(MAX_SIDE);
    loop {
        let scaled = if target == side { square.clone() } else { square.resize_exact(target, target, FilterType::Lanczos3) };
        let mut png = Vec::new();
        DynamicImage::ImageRgba8(scaled.into_rgba8()).write_to(&mut Cursor::new(&mut png), ImageFormat::Png).map_err(|e| e.to_string())?;
        if png.len() <= MAX_BYTES {
            return Ok(png);
        }
        if target <= 32 {
            return Err(t("native.state.picture.thatPictureIsTooDetailed").into());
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
        let png = PictureCrop::new(image).unwrap().encode().unwrap();
        assert!(png.len() <= MAX_BYTES);
        let decoded = image::load_from_memory(&png).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (MAX_SIDE, MAX_SIDE));
        assert!(decode(&png).is_ok());
    }

    #[test]
    fn keeps_small_pictures_small() {
        let image = DynamicImage::ImageRgba8(image::RgbaImage::new(64, 80));
        let png = PictureCrop::new(image).unwrap().encode().unwrap();
        let decoded = image::load_from_memory(&png).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (64, 64));
    }

    #[test]
    fn uploads_the_zoomed_region_shown_after_dragging() {
        let image = DynamicImage::ImageRgba8(image::RgbaImage::from_fn(160, 80, |x, y| image::Rgba([x as u8, y as u8, 90, 255])));
        let mut crop = PictureCrop::new(image).unwrap();
        assert_eq!(crop.region(), CropRegion { x: 40, y: 0, side: 80 });
        crop.set_zoom(200);
        crop.pan(-3., 2.);
        assert_eq!(crop.region(), CropRegion { x: 120, y: 0, side: 40 });
        let decoded = image::load_from_memory(&crop.encode().unwrap()).unwrap().into_rgba8();
        assert_eq!(decoded.dimensions(), (40, 40));
        assert_eq!(*decoded.get_pixel(0, 0), image::Rgba([120, 0, 90, 255]));
        assert_eq!(*decoded.get_pixel(39, 39), image::Rgba([159, 39, 90, 255]));
        crop.set_zoom(100);
        assert_eq!(crop.region(), CropRegion { x: 80, y: 0, side: 80 });
        crop.reset();
        assert_eq!(crop.region(), CropRegion { x: 40, y: 0, side: 80 });
    }
}
