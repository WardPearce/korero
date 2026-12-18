//! Server banners and channel background images. These are HTTPS images hosted outside the server.

use std::io::{Cursor, Read};
use std::sync::Arc;
use std::time::Duration;

use gpui::{img, App, Asset, Img, ObjectFit, RenderImage, SharedString, StyledImage, Window};

use crate::state::runtime::run;

const MAX_BYTES: usize = 8 * 1024 * 1024;

pub(super) fn artwork(url: String) -> Img {
    load(url, false)
}

/// The image blurred like the web client's server banner (`filter: blur(3px)`). GPUI can't
/// filter images while drawing, so the pixels are blurred once when the image loads.
pub(super) fn blurred_artwork(url: String) -> Img {
    load(url, true)
}

fn load(url: String, blurred: bool) -> Img {
    let source = (SharedString::from(url), blurred);
    img(move |window: &mut Window, cx: &mut App| window.use_asset::<Artwork>(&source, cx).flatten().map(Ok))
        .object_fit(ObjectFit::Cover)
}

struct Artwork;

impl Asset for Artwork {
    /// The URL, and whether to blur it.
    type Source = (SharedString, bool);
    type Output = Option<Arc<RenderImage>>;

    fn load((url, blurred): Self::Source, _: &mut App) -> impl std::future::Future<Output = Self::Output> + Send + 'static {
        run(async move { tokio::task::spawn_blocking(move || download(&url, blurred)).await.ok().flatten() })
    }
}

fn download(url: &str, blurred: bool) -> Option<Arc<RenderImage>> {
    if !korero_client::administration::valid_image_url(url) {
        return None;
    }
    let response = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout(Duration::from_secs(8))
        .build()
        .get(url)
        .call()
        .ok()?;
    let mut bytes = Vec::new();
    response.into_reader().take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() > MAX_BYTES {
        return None;
    }
    if blurred {
        blurred_image(&bytes)
    } else {
        bounded_image(&bytes, 4096)
    }
}

/// The banner spans the channel pane, roughly this wide.
const BLUR_WIDTH: u32 = 400;
/// CSS `blur(3px)` is a Gaussian with this standard deviation, in CSS pixels.
const BLUR_SIGMA: f32 = 3.;

/// Scales the image to about the width it's drawn at, so the blur matches the web client's
/// on screen, then blurs it. The small image is also cheap to blur.
fn blurred_image(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    let image = decode(bytes, 4096)?;
    let image = if image.width() > BLUR_WIDTH {
        let height = (u64::from(image.height()) * u64::from(BLUR_WIDTH) / u64::from(image.width())).max(1) as u32;
        image::imageops::resize(&image, BLUR_WIDTH, height, image::imageops::FilterType::Triangle)
    } else {
        image
    };
    Some(render(image::imageops::blur(&image, BLUR_SIGMA)))
}

/// Decode a single frame. Bounds also apply to images that expand considerably when decoded.
pub(super) fn bounded_image(bytes: &[u8], maximum_side: u32) -> Option<Arc<RenderImage>> {
    decode(bytes, maximum_side).map(render)
}

fn decode(bytes: &[u8], maximum_side: u32) -> Option<image::RgbaImage> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(maximum_side);
    limits.max_image_height = Some(maximum_side);
    limits.max_alloc = Some(u64::from(maximum_side).pow(2) * 4);
    reader.limits(limits);
    Some(reader.decode().ok()?.into_rgba8())
}

/// GPUI draws BGRA.
fn render(mut pixels: image::RgbaImage) -> Arc<RenderImage> {
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    Arc::new(RenderImage::new([image::Frame::new(pixels)]))
}
