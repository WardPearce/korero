//! Server banners and channel background images. These are HTTPS images hosted outside the server.

use std::io::{Cursor, Read};
use std::sync::Arc;
use std::time::Duration;

use gpui::{img, App, Asset, Img, ObjectFit, RenderImage, SharedString, StyledImage, Window};

use crate::state::runtime::run;

const MAX_BYTES: usize = 8 * 1024 * 1024;

pub(super) fn artwork(url: String) -> Img {
    let source = SharedString::from(url);
    img(move |window: &mut Window, cx: &mut App| window.use_asset::<Artwork>(&source, cx).flatten().map(Ok))
        .object_fit(ObjectFit::Cover)
}

struct Artwork;

impl Asset for Artwork {
    type Source = SharedString;
    type Output = Option<Arc<RenderImage>>;

    fn load(source: Self::Source, _: &mut App) -> impl std::future::Future<Output = Self::Output> + Send + 'static {
        run(async move { tokio::task::spawn_blocking(move || download(&source)).await.ok().flatten() })
    }
}

fn download(url: &str) -> Option<Arc<RenderImage>> {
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
    bounded_image(&bytes, 4096)
}

/// Decode a single frame. Bounds also apply to images that expand considerably when decoded.
pub(super) fn bounded_image(bytes: &[u8], maximum_side: u32) -> Option<Arc<RenderImage>> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(maximum_side);
    limits.max_image_height = Some(maximum_side);
    limits.max_alloc = Some(u64::from(maximum_side).pow(2) * 4);
    reader.limits(limits);
    let mut pixels = reader.decode().ok()?.into_rgba8();
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new([image::Frame::new(pixels)])))
}
