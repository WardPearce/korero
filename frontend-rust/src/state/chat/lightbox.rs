//! The full-window image viewer (`MediaViewer.svelte`): one image, or every image of a message as
//! a gallery, with zoom and pan.

use crate::i18n::t_with;
use std::collections::HashMap;
use std::sync::Arc;

use gpui::{point, AppContext, Context, Entity, EventEmitter, FocusHandle, Pixels, Point, RenderImage, Subscription, Task};
use korero_client::chat::ChatConnection;

use crate::app::KoreroApp;
use crate::state::runtime::run;

use super::media::{decode_image, AttachmentRef};

/// Below 1 the image shrinks under its fitted size; 1 is the fitted size the viewer opens at.
pub const MIN_SCALE: f32 = 0.25;
pub const MAX_SCALE: f32 = 8.;
/// How far a click on an unzoomed image zooms in.
pub const CLICK_SCALE: f32 = 2.5;
/// Full images are decoded no larger than this, which leaves detail to zoom into.
const MAX_SIDE: u32 = 4096;

/// What the viewer shows.
#[derive(Clone)]
pub enum LightboxItem {
    /// A message's attachment, downloaded at full size when shown.
    Attachment(AttachmentRef),
    /// A link preview's image, already loaded, and the address it came from.
    Linked { name: String, image: Arc<RenderImage>, url: String },
}

impl LightboxItem {
    pub fn name(&self) -> &str {
        match self {
            Self::Attachment(file) => &file.info.name,
            Self::Linked { name, .. } => name,
        }
    }
}

pub enum Slide {
    Loading,
    /// `owned` images were decoded for the viewer and are released with it; the others belong
    /// to the link preview cache.
    Ready { image: Arc<RenderImage>, owned: bool },
    Failed(String),
}

pub enum LightboxEvent {
    Close,
    Save(AttachmentRef),
}

pub struct Lightbox {
    pub items: Vec<LightboxItem>,
    pub index: usize,
    pub scale: f32,
    /// The image's offset from the stage's centre.
    pub offset: Point<Pixels>,
    pub focus: FocusHandle,
    pub(crate) focused: bool,
    /// Where the pointer was at the last press or move while the button is down.
    pub(crate) drag: Option<Point<Pixels>>,
    /// The press became a pan, so releasing it isn't a click.
    pub(crate) moved: bool,
    slides: HashMap<usize, Slide>,
    loads: HashMap<usize, Task<()>>,
    connection: Option<ChatConnection>,
}

impl EventEmitter<LightboxEvent> for Lightbox {}

impl Lightbox {
    fn new(items: Vec<LightboxItem>, index: usize, connection: Option<ChatConnection>, cx: &mut Context<Self>) -> Self {
        let mut lightbox = Self {
            index: index.min(items.len().saturating_sub(1)),
            items,
            scale: 1.,
            offset: Point::default(),
            focus: cx.focus_handle(),
            focused: false,
            drag: None,
            moved: false,
            slides: HashMap::new(),
            loads: HashMap::new(),
            connection,
        };
        lightbox.load_around(cx);
        lightbox
    }

    pub fn current(&self) -> Option<&LightboxItem> {
        self.items.get(self.index)
    }

    pub fn slide(&self) -> Option<&Slide> {
        self.slides.get(&self.index)
    }

    /// The item's place in its gallery, such as "2 of 5"; none for a single image.
    pub fn position(&self) -> Option<String> {
        (self.items.len() > 1).then(|| t_with("chat.embed.position", &[("index", &(self.index + 1)), ("count", &self.items.len())]))
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        cx.emit(LightboxEvent::Close);
    }

    pub fn save(&mut self, cx: &mut Context<Self>) {
        if let Some(LightboxItem::Attachment(file)) = self.current() {
            cx.emit(LightboxEvent::Save(file.clone()));
        }
    }

    /// Shows the previous (`-1`) or next (`1`) item, wrapping around.
    pub fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let count = self.items.len();
        if count < 2 { return }
        self.index = (self.index as isize + by).rem_euclid(count as isize) as usize;
        self.reset(cx);
        self.load_around(cx);
    }

    pub fn reset(&mut self, cx: &mut Context<Self>) {
        self.scale = 1.;
        self.offset = Point::default();
        cx.notify();
    }

    /// Zooms to `next` while keeping `around` (relative to the stage's centre) over the same
    /// point of the image.
    pub fn zoom_to(&mut self, next: f32, around: Point<Pixels>, cx: &mut Context<Self>) {
        (self.scale, self.offset) = zoom(self.scale, self.offset, next, around);
        cx.notify();
    }

    pub fn pan(&mut self, by: Point<Pixels>, cx: &mut Context<Self>) {
        if self.scale <= 1. { return }
        self.offset = self.offset + by;
        cx.notify();
    }

    /// Loads the shown item and its neighbours, and releases the rest.
    fn load_around(&mut self, cx: &mut Context<Self>) {
        let count = self.items.len();
        if count == 0 { return }
        let wanted = [self.index, (self.index + 1) % count, (self.index + count - 1) % count];
        let stale: Vec<usize> = self.slides.keys().copied().filter(|index| !wanted.contains(index)).collect();
        for index in stale {
            self.loads.remove(&index);
            if let Some(Slide::Ready { image, owned: true }) = self.slides.remove(&index) {
                cx.drop_image(image, None);
            }
        }
        for index in wanted {
            self.load(index, cx);
        }
    }

    fn load(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.slides.contains_key(&index) { return }
        let file = match &self.items[index] {
            LightboxItem::Linked { image, .. } => {
                self.slides.insert(index, Slide::Ready { image: image.clone(), owned: false });
                return;
            }
            LightboxItem::Attachment(file) => file.clone(),
        };
        self.slides.insert(index, Slide::Loading);
        let connection = self.connection.clone();
        let decoded = run(async move {
            let bytes = file.download(connection.as_ref()).await?;
            tokio::task::spawn_blocking(move || decode_image(&bytes, MAX_SIDE, MAX_SIDE)).await.map_err(|error| error.to_string())?
        });
        let task = cx.spawn(async move |this, cx| {
            let result = decoded.await;
            let _ = this.update(cx, |lightbox, cx| {
                if lightbox.loads.remove(&index).is_none() {
                    // Released while loading.
                    if let Ok(image) = result { cx.drop_image(image, None) }
                    return;
                }
                lightbox.slides.insert(index, match result {
                    Ok(image) => Slide::Ready { image, owned: true },
                    Err(error) => Slide::Failed(error),
                });
                cx.notify();
            });
        });
        self.loads.insert(index, task);
    }

    fn release(&mut self, cx: &mut Context<Self>) {
        self.loads.clear();
        for (_, slide) in self.slides.drain() {
            if let Slide::Ready { image, owned: true } = slide {
                cx.drop_image(image, None);
            }
        }
    }
}

/// The scale and offset after zooming from `scale` to `next` around `around`. An image no larger
/// than its fitted size has nothing to pan, so it stays centred.
pub(crate) fn zoom(scale: f32, offset: Point<Pixels>, next: f32, around: Point<Pixels>) -> (f32, Point<Pixels>) {
    let target = next.clamp(MIN_SCALE, MAX_SCALE);
    if target <= 1. {
        return (target, Point::default());
    }
    let ratio = target / scale;
    (target, point(around.x - (around.x - offset.x) * ratio, around.y - (around.y - offset.y) * ratio))
}

/// The size an image of `natural` size takes in `area` at zoom 1: as large as it is, shrunk to fit.
pub(crate) fn fit(natural: (f32, f32), area: (f32, f32)) -> (f32, f32) {
    let (width, height) = (natural.0.max(1.), natural.1.max(1.));
    let scale = (area.0.max(0.) / width).min(area.1.max(0.) / height).min(1.);
    (width * scale, height * scale)
}

impl KoreroApp {
    /// Opens `items` in the viewer at `index`.
    pub(crate) fn open_chat_lightbox(&mut self, items: Vec<LightboxItem>, index: usize, cx: &mut Context<Self>) {
        if items.is_empty() { return }
        self.close_chat_lightbox(cx);
        self.active_field = None;
        self.open_select = None;
        let connection = self.chat.room.as_ref().map(|room| room.connection.clone());
        let lightbox: Entity<Lightbox> = cx.new(|cx| Lightbox::new(items, index, connection, cx));
        let events: Subscription = cx.subscribe(&lightbox, |app, _, event: &LightboxEvent, cx| match event {
            LightboxEvent::Close => app.close_chat_lightbox(cx),
            LightboxEvent::Save(file) => app.save_chat_attachment(file.clone(), cx),
        });
        self.chat.lightbox = Some((lightbox, events));
        cx.notify();
    }

    pub(crate) fn close_chat_lightbox(&mut self, cx: &mut Context<Self>) {
        if let Some((lightbox, _)) = self.chat.lightbox.take() {
            lightbox.update(cx, Lightbox::release);
            cx.notify();
        }
    }

    /// Closes the viewer if it shows a file of message `id`, which was deleted.
    pub(crate) fn close_chat_lightbox_for(&mut self, id: &str, cx: &mut Context<Self>) {
        let showing = self.chat.lightbox.as_ref().is_some_and(|(lightbox, _)| lightbox.read(cx).items.iter()
            .any(|item| matches!(item, LightboxItem::Attachment(file) if file.id.message_id == id)));
        if showing {
            self.close_chat_lightbox(cx);
        }
    }

    pub(crate) fn chat_lightbox(&self) -> Option<Entity<Lightbox>> {
        self.chat.lightbox.as_ref().map(|(lightbox, _)| lightbox.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::px;

    #[test]
    fn zooming_keeps_the_point_under_the_pointer() {
        let (scale, offset) = zoom(1., Point::default(), 2., point(px(100.), px(-50.)));
        assert_eq!(scale, 2.);
        // The image point under (100, -50) was 100 px right of centre; at 2× it is 200 px right,
        // so the image moves 100 px left to keep it there.
        assert_eq!(offset, point(px(-100.), px(50.)));
    }

    #[test]
    fn zooming_out_to_fitted_size_recentres() {
        let (scale, offset) = zoom(3., point(px(40.), px(40.)), 0.8, point(px(10.), px(10.)));
        assert_eq!((scale, offset), (0.8, Point::default()));
        assert_eq!(zoom(1., Point::default(), 100., Point::default()).0, MAX_SCALE);
        assert_eq!(zoom(1., Point::default(), 0.01, Point::default()).0, MIN_SCALE);
    }

    #[test]
    fn images_fit_without_growing() {
        assert_eq!(fit((400., 300.), (1000., 1000.)), (400., 300.));
        assert_eq!(fit((2000., 1000.), (1000., 1000.)), (1000., 500.));
        assert_eq!(fit((1000., 2000.), (1000., 500.)), (250., 500.));
    }
}
