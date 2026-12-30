//! The full-window image viewer and the grid a message's images are shown in.

use crate::i18n::{t, t_with};
use std::cell::Cell;
use std::rc::Rc;

use gpui::{canvas, div, img, prelude::*, px, AnyElement, Bounds, Context, CursorStyle, FontWeight, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit, Pixels, Point, Render, ScrollDelta, ScrollEvent, SharedString, Window};

use crate::app::KoreroApp;
use crate::components::{Button, IconButton};
use crate::state::chat::lightbox::{fit, Lightbox, LightboxItem, Slide, CLICK_SCALE, MAX_SCALE, MIN_SCALE};
use crate::state::chat::{AttachmentRef, PreviewImage};
use crate::theme::{self, *};
use crate::ui;

const TOOLBAR_HEIGHT: f32 = 48.;
const STAGE_PADDING: f32 = 12.;
/// The gallery's width (`.chat-gallery`: `min(100%, 26rem)`) and the gap between its tiles.
const GALLERY_WIDTH: f32 = 416.;
const GALLERY_GAP: f32 = 4.;

thread_local! {
    /// The stage's bounds at the last paint, to place zooms under the pointer.
    static STAGE: Rc<Cell<Bounds<Pixels>>> = Rc::new(Cell::new(Bounds::default()));
}

fn from_stage_centre(position: Point<Pixels>) -> Point<Pixels> {
    let stage = STAGE.with(|stage| stage.get());
    position - stage.center()
}

impl Lightbox {
    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let image = matches!(self.slide(), Some(Slide::Ready { .. }));
        match key {
            "escape" => self.close(cx),
            "left" => self.step(-1, cx),
            "right" => self.step(1, cx),
            "+" | "=" if image => self.zoom_to(self.scale * 1.25, Point::default(), cx),
            "-" if image => self.zoom_to(self.scale / 1.25, Point::default(), cx),
            "0" if image => self.reset(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let image = matches!(self.slide(), Some(Slide::Ready { .. }));
        let name = self.current().map(|item| item.name().to_owned()).unwrap_or_default();
        let current = self.current().cloned();
        div().absolute().top_0().left_0().right_0().h(px(TOOLBAR_HEIGHT)).occlude()
            .flex().items_center().gap(px(4.)).pl(px(14.)).pr(px(10.))
            .bg(theme::background().opacity(0.7))
            .child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(name))
            .when_some(self.position(), |bar, position| bar.child(
                div().flex_none().text_size(text_small()).text_color(muted_foreground()).child(position)))
            .when(image, |bar| bar
                .child(IconButton::new("lightbox-zoom-out", "zoom-out").ghost().tooltip(t("chat.embed.zoomOut")).disabled(self.scale <= MIN_SCALE)
                    .on_click(cx.listener(|lightbox, _, _, cx| lightbox.zoom_to(lightbox.scale / 1.25, Point::default(), cx))))
                .child(div().min_w(px(44.)).text_center().text_size(text_small()).text_color(muted_foreground())
                    .child(format!("{}%", (self.scale * 100.).round())))
                .child(IconButton::new("lightbox-zoom-in", "zoom-in").ghost().tooltip(t("chat.embed.zoomIn")).disabled(self.scale >= MAX_SCALE)
                    .on_click(cx.listener(|lightbox, _, _, cx| lightbox.zoom_to(lightbox.scale * 1.25, Point::default(), cx))))
                .child(IconButton::new("lightbox-reset", "rotate-ccw").ghost().tooltip(t("chat.embed.resetZoom")).disabled(self.scale == 1.)
                    .on_click(cx.listener(|lightbox, _, _, cx| lightbox.reset(cx)))))
            .map(|bar| match current {
                Some(LightboxItem::Attachment(_)) => bar.child(IconButton::new("lightbox-save", "download").ghost().tooltip(t("native.chat.lightbox.download"))
                    .on_click(cx.listener(|lightbox, _, _, cx| lightbox.save(cx)))),
                Some(LightboxItem::Linked { url, .. }) => bar.child(IconButton::new("lightbox-original", "external-link").ghost()
                    .tooltip(t("chat.embed.openOriginal")).on_click(move |_, _, cx| cx.open_url(&url))),
                None => bar,
            })
            .child(IconButton::new("lightbox-close", "x").ghost().tooltip(t("native.chat.lightbox.close"))
                .on_click(cx.listener(|lightbox, _, _, cx| lightbox.close(cx))))
    }

    fn stage(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = window.viewport_size();
        let area = (f32::from(viewport.width), f32::from(viewport.height) - TOOLBAR_HEIGHT);
        let content: AnyElement = match self.slide() {
            Some(Slide::Ready { image, .. }) => {
                let size = image.size(0);
                let (width, height) = fit((size.width.0 as f32, size.height.0 as f32),
                    (area.0 - STAGE_PADDING * 2., area.1 - STAGE_PADDING * 2.));
                let (width, height) = (width * self.scale, height * self.scale);
                let left = area.0 / 2. + f32::from(self.offset.x) - width / 2.;
                let top = area.1 / 2. + f32::from(self.offset.y) - height / 2.;
                div().absolute().left(px(left)).top(px(top)).w(px(width)).h(px(height))
                    .rounded(radius_sm()).overflow_hidden().child(img(image.clone()).size_full())
                    .into_any_element()
            }
            Some(Slide::Failed(error)) => div().size_full().flex().items_center().justify_center()
                .child(div().max_w(px(420.)).text_center().text_color(muted_foreground()).child(error.clone())).into_any_element(),
            _ => div().size_full().flex().items_center().justify_center()
                .child(ui::hint_text(t("native.chat.lightbox.loadingImage"))).into_any_element(),
        };
        let cursor = if self.drag.is_some() && self.scale > 1. {
            CursorStyle::ClosedHand
        } else if self.scale > 1. {
            CursorStyle::OpenHand
        } else {
            CursorStyle::PointingHand
        };
        div().id("lightbox-stage").absolute().top(px(TOOLBAR_HEIGHT)).left_0().right_0().bottom_0().overflow_hidden()
            .cursor(cursor)
            .child(canvas(|bounds, _, _| STAGE.with(|stage| stage.set(bounds)), |_, _, _, _| {}).absolute().size_full())
            .child(content)
            .on_scroll(cx.listener(|lightbox, event: &ScrollEvent, _, cx| {
                let exponent = match event.delta {
                    ScrollDelta::Pixels(delta) => f32::from(delta.y) * 0.0015,
                    ScrollDelta::Lines(delta) => delta.y * 0.15,
                };
                lightbox.zoom_to(lightbox.scale * exponent.exp(), from_stage_centre(event.position), cx);
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(|lightbox, event: &MouseDownEvent, _, cx| {
                lightbox.drag = Some(event.position);
                lightbox.moved = false;
                cx.stop_propagation();
            }))
            .on_mouse_move(cx.listener(|lightbox, event: &MouseMoveEvent, _, cx| {
                let Some(last) = lightbox.drag.filter(|_| event.pressed_button == Some(MouseButton::Left)) else { return };
                let by = event.position - last;
                lightbox.drag = Some(event.position);
                if lightbox.scale > 1. {
                    if f32::from(by.x.abs() + by.y.abs()) > 1. {
                        lightbox.moved = true;
                    }
                    lightbox.pan(by, cx);
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|lightbox, event: &MouseUpEvent, _, cx| {
                // A click zooms in on the clicked point, or back to the fitted size; a pan isn't a click.
                if lightbox.drag.take().is_none() || lightbox.moved { return cx.notify() }
                if !matches!(lightbox.slide(), Some(Slide::Ready { .. })) { return }
                if lightbox.scale > 1. {
                    lightbox.reset(cx);
                } else {
                    lightbox.zoom_to(CLICK_SCALE, from_stage_centre(event.position), cx);
                }
            }))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|lightbox, _, _, cx| {
                if lightbox.drag.take().is_some() { cx.notify() }
            }))
    }
}

/// A round previous or next button at the stage's edge.
fn step_button(id: &'static str, icon: &'static str, tooltip: &'static str, left: bool, cx: &mut Context<Lightbox>) -> impl IntoElement {
    let by = if left { -1 } else { 1 };
    div().absolute().top(relative_half()).mt(px(-22.)).when(left, |el| el.left(px(12.))).when(!left, |el| el.right(px(12.)))
        .occlude().rounded_full().bg(theme::background().opacity(0.75))
        .child(IconButton::new(id, icon).ghost().tooltip(tooltip)
            .on_click(cx.listener(move |lightbox, _, _, cx| lightbox.step(by, cx))))
}

fn relative_half() -> gpui::DefiniteLength {
    gpui::relative(0.5)
}

impl Render for Lightbox {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.focused {
            self.focused = true;
            let focus = self.focus.clone();
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        }
        let gallery = self.items.len() > 1;
        div().id("lightbox").absolute().inset_0().occlude().track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            // `color-mix(in srgb, var(--background) 92%, black)`
            .bg(theme::background()).child(div().absolute().inset_0().bg(theme::black(0.08)))
            .text_color(foreground())
            .child(self.stage(window, cx))
            .child(self.toolbar(cx))
            .when(gallery, |el| el
                .child(step_button("lightbox-previous", "chevron-left", t("chat.embed.previous"), true, cx))
                .child(step_button("lightbox-next", "chevron-right", t("chat.embed.next"), false, cx)))
    }
}

/// Each tile's size in a gallery of `count`, as `.chat-gallery` lays them out: two columns for two
/// or four, one large tile beside two stacked for three, and three columns otherwise.
pub(crate) fn gallery_tiles(count: usize) -> Vec<(f32, f32)> {
    let square = |columns: f32| {
        let side = (GALLERY_WIDTH - GALLERY_GAP * (columns - 1.)) / columns;
        (side, side)
    };
    match count {
        3 => {
            let small = (GALLERY_WIDTH - GALLERY_GAP) / 3.;
            vec![(small * 2., small * 2. + GALLERY_GAP), (small, small), (small, small)]
        }
        2 | 4 => vec![square(2.); count],
        _ => vec![square(3.); count],
    }
}

impl KoreroApp {
    /// Several images sent together, as a grid that opens them in the viewer.
    pub(super) fn image_gallery(&mut self, files: &[AttachmentRef], cx: &mut Context<Self>) -> AnyElement {
        let key = files.first().map(|file| format!("{}-{}", file.id.message_id, file.id.index)).unwrap_or_default();
        let items: Vec<LightboxItem> = files.iter().cloned().map(LightboxItem::Attachment).collect();
        if !self.checks.contains("chat.preview") {
            let label = t_with("native.chat.lightbox.showImages", &[("count", &files.len())]);
            return Button::new(SharedString::from(format!("show-gallery-{key}"))).small().ghost().icon("image").label(label)
                .on_click(cx.listener(move |app, _, _, cx| app.open_chat_lightbox(items.clone(), 0, cx)))
                .into_any_element();
        }
        let sizes = gallery_tiles(files.len());
        let mut tiles: Vec<AnyElement> = files.iter().zip(&sizes).enumerate().map(|(index, (file, &(width, height)))| {
            let items = items.clone();
            let tile = div().id(SharedString::from(format!("gallery-{key}-{index}"))).flex_none().w(px(width)).h(px(height))
                .flex().items_center().justify_center().rounded(radius_sm()).overflow_hidden().bg(theme::muted()).cursor_pointer()
                .tooltip(crate::components::Tooltip::text(file.info.name.clone()))
                .on_click(cx.listener(move |app, _, _, cx| app.open_chat_lightbox(items.clone(), index, cx)));
            match self.attachment_preview(file, cx) {
                Some(PreviewImage::Ready(image)) => tile.child(img(image).size_full().object_fit(ObjectFit::Cover)),
                Some(PreviewImage::Loading) => tile,
                _ => tile.child(ui::icon("image", 22., muted_foreground())),
            }.into_any_element()
        }).collect();
        let grid = div().flex().flex_wrap().gap(px(GALLERY_GAP)).w(px(GALLERY_WIDTH)).max_w_full();
        if tiles.len() == 3 {
            let stacked = tiles.split_off(1);
            return grid.flex_nowrap().children(tiles)
                .child(div().flex().flex_col().gap(px(GALLERY_GAP)).children(stacked))
                .into_any_element();
        }
        grid.children(tiles).into_any_element()
    }

    /// Opens a link preview's image in the viewer.
    pub(super) fn open_linked_image(&mut self, image: std::sync::Arc<gpui::RenderImage>, url: &str, cx: &mut Context<Self>) {
        let name = url::Url::parse(url).ok()
            .and_then(|parsed| parsed.path_segments().and_then(|mut segments| segments.next_back().map(str::to_owned)))
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| url.to_owned());
        self.open_chat_lightbox(vec![LightboxItem::Linked { name, image, url: url.to_owned() }], 0, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::point;

    #[test]
    fn gallery_layouts_follow_the_web_grid() {
        assert_eq!(gallery_tiles(2), vec![(206., 206.); 2]);
        assert_eq!(gallery_tiles(4).len(), 4);
        let three = gallery_tiles(3);
        // The large tile is as tall as the two stacked beside it, and the row fills the width.
        assert!((three[0].1 - (three[1].1 * 2. + GALLERY_GAP)).abs() < 0.01);
        assert!((three[0].0 + GALLERY_GAP + three[1].0 - GALLERY_WIDTH).abs() < 0.01);
        assert_eq!(gallery_tiles(7), vec![(136., 136.); 7]);
    }

    #[test]
    fn zoom_points_are_relative_to_the_stage() {
        STAGE.with(|stage| stage.set(Bounds::new(point(px(0.), px(48.)), gpui::size(px(800.), px(600.)))));
        assert_eq!(from_stage_centre(point(px(500.), px(348.))), point(px(100.), px(0.)));
    }
}
