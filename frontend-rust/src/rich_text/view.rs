//! A read-only [`RichDoc`] for message text: formatted chat markup, or plain text with its links.

use std::ops::Range;
use std::rc::Rc;

use gpui::{
    App, Bounds, CursorStyle, Element, ElementId, GlobalElementId, Hitbox, HitboxBehavior, LayoutId, MouseButton,
    MouseUpEvent, Pixels, Style, Window,
};
use linkify::{LinkFinder, LinkKind};

use super::doc::RichDoc;
use super::layout::{Decorations, Layout, Style as TextStyle};

/// Message text: `html` when the message has it and it reads, else `text` with its URLs linked.
pub fn message(text: &str, html: Option<&str>) -> RichText {
    if let Some(html) = html {
        let parsed = super::html::parse(html);
        if !parsed.doc.text().trim().is_empty() {
            let mut links = parsed.links;
            let found: Vec<_> = find_links(parsed.doc.text()).into_iter().filter(|(range, _)| {
                !links.iter().any(|(existing, _)| existing.start < range.end && range.start < existing.end)
            }).collect();
            links.extend(found);
            return RichText { doc: Rc::new(parsed.doc), links: Rc::new(links) };
        }
    }
    RichText { links: Rc::new(find_links(text)), doc: Rc::new(RichDoc::from_plain(text)) }
}

/// Web links in `text`: those with an http(s) scheme, and `www.` addresses.
fn find_links(text: &str) -> Vec<(Range<usize>, String)> {
    let mut finder = LinkFinder::new();
    finder.kinds(&[LinkKind::Url]).url_must_have_scheme(false);
    finder.links(text).filter_map(|link| {
        let lower = link.as_str().to_ascii_lowercase();
        let url = if lower.starts_with("www.") {
            format!("https://{}", link.as_str())
        } else if lower.starts_with("https://") || lower.starts_with("http://") {
            link.as_str().to_owned()
        } else {
            return None;
        };
        Some((link.start()..link.end(), url))
    }).collect()
}

pub struct RichText {
    doc: Rc<RichDoc>,
    links: Rc<Vec<(Range<usize>, String)>>,
}

impl Element for RichText {
    type RequestLayoutState = ();
    type PrepaintState = Option<(Layout, Hitbox)>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&gpui::InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let doc = self.doc.clone();
        let links = self.links.clone();
        let style = TextStyle::from_window(window);
        let mut layout_style = Style::default();
        layout_style.size.width = gpui::relative(1.).into();
        let _ = cx;
        let id = window.request_measured_layout(layout_style, move |known, available, window, _| {
            let width = known.width.unwrap_or(match available.width {
                gpui::AvailableSpace::Definite(width) => width,
                _ => gpui::px(600.),
            });
            Layout::build(&doc, Decorations { links: &links, ..Default::default() }, &style, width, window).size
        });
        (id, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        _: &mut App,
    ) -> Self::PrepaintState {
        let style = TextStyle::from_window(window);
        let layout = Layout::build(&self.doc, Decorations { links: &self.links, ..Default::default() }, &style, bounds.size.width, window);
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        Some((layout, hitbox))
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        state: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some((layout, hitbox)) = state.take() else { return };
        layout.paint(bounds.origin, &[], gpui::transparent_black(), window, cx);
        if self.links.is_empty() {
            return;
        }
        if hitbox.is_hovered(window) && layout.link_at(window.mouse_position() - bounds.origin, &self.links).is_some() {
            window.set_cursor_style(CursorStyle::PointingHand, &hitbox);
        }
        let links = self.links.clone();
        let layout = Rc::new(layout);
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if phase.bubble() && event.button == MouseButton::Left && hitbox.is_hovered(window) {
                if let Some(url) = layout.link_at(event.position - bounds.origin, &links) {
                    cx.open_url(url);
                }
            }
        });
    }
}
