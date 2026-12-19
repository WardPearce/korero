//! A read-only [`RichDoc`] for message text: formatted chat markup, or plain text with its links.

use std::ops::Range;
use std::rc::Rc;

use gpui::{
    App, Bounds, CursorStyle, Element, ElementId, Entity, GlobalElementId, Hitbox, HitboxBehavior, LayoutId, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Style, Window,
};
use linkify::{LinkFinder, LinkKind};

use super::doc::{Atom, RichDoc};
use super::layout::{Decorations, Layout, Style as TextStyle};

/// Called with a mention someone clicked in a message.
pub type MentionHandler = Rc<dyn Fn(&Atom, &mut Window, &mut App)>;

/// Message text: `html` when the message has it and it reads, else `text` with its URLs linked.
/// Timestamp tokens show in the reader's time zone, on the 24-hour clock when `twenty_four`.
pub fn message(text: &str, html: Option<&str>, twenty_four: bool) -> RichText {
    let (mut doc, mut links) = match html.map(super::html::parse).filter(|parsed| !parsed.doc.text().trim().is_empty()) {
        Some(parsed) => (parsed.doc, parsed.links),
        None => (RichDoc::from_plain(text), Vec::new()),
    };
    let now = chrono::Utc::now().timestamp();
    super::timestamps::render(&mut doc, &mut links, now, twenty_four);
    let found: Vec<_> = find_links(doc.text()).into_iter().filter(|(range, _)| {
        !links.iter().any(|(existing, _)| existing.start < range.end && range.start < existing.end)
            && !doc.atoms().iter().any(|(atom, _)| atom.start < range.end && range.start < atom.end)
    }).collect();
    links.extend(found);
    RichText { doc: Rc::new(doc), links: Rc::new(links), selection: None, on_mention: None }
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
    selection: Option<Entity<Selection>>,
    on_mention: Option<MentionHandler>,
}

#[derive(Default)]
pub struct Selection {
    anchor: usize,
    end: usize,
    dragging: bool,
}

impl Selection {
    fn range(&self) -> Range<usize> {
        self.anchor.min(self.end)..self.anchor.max(self.end)
    }
}

impl RichText {
    pub fn selectable(mut self, selection: Entity<Selection>) -> Self {
        self.selection = Some(selection);
        self
    }

    pub fn on_mention(mut self, handler: MentionHandler) -> Self {
        self.on_mention = Some(handler);
        self
    }

    pub fn selected_text(&self, cx: &App) -> Option<String> {
        let range = self.selection.as_ref()?.read(cx).range();
        let range = self.doc.expand_to_atoms(range);
        let text = self.doc.plain(range);
        (!text.is_empty()).then_some(text)
    }

    /// The distinct web links in the message, in order, outside code, at most `limit`
    /// (`messageLinks` in `embeds.ts`).
    pub fn web_links(&self, limit: usize) -> Vec<String> {
        use super::doc::{BlockKind, Marks};
        let code_lines: Vec<_> = self.doc.lines().filter(|line| line.kind == BlockKind::CodeBlock).map(|line| line.range).collect();
        let mut links: Vec<_> = self.links.iter()
            .filter(|(range, _)| !self.doc.marks_of(range.start).contains(Marks::CODE)
                && !code_lines.iter().any(|line| line.start <= range.start && range.start <= line.end))
            .collect();
        links.sort_by_key(|(range, _)| range.start);
        let mut found: Vec<String> = Vec::new();
        for (_, url) in links {
            let lower = url.to_ascii_lowercase();
            if (lower.starts_with("https://") || lower.starts_with("http://")) && !found.contains(url) {
                found.push(url.clone());
            }
        }
        found.truncate(limit);
        found
    }

    /// The server emojis the message shows, for loading their images.
    pub fn emoji_ids(&self) -> impl Iterator<Item = &str> {
        self.doc.atoms().iter().filter_map(|(_, atom)| match atom {
            Atom::Emoji { id, .. } => Some(id.as_str()),
            _ => None,
        })
    }
}

fn mention_at<'a>(doc: &'a RichDoc, layout: &Layout, position: gpui::Point<Pixels>) -> Option<&'a Atom> {
    let offset = layout.offset_at(position)?;
    doc.atoms().iter().find(|(range, atom)| range.contains(&offset) && matches!(atom, Atom::Mention { .. })).map(|(_, atom)| atom)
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
        let selected = self.selection.as_ref().map_or_else(Vec::new, |state| layout.selection_rects(state.read(cx).range()));
        layout.paint(bounds.origin, &selected, crate::theme::primary().opacity(0.28), window, cx);
        if self.links.is_empty() && self.selection.is_none() && self.on_mention.is_none() {
            return;
        }
        if hitbox.is_hovered(window) {
            let position = window.mouse_position() - bounds.origin;
            let mention = self.on_mention.is_some() && mention_at(&self.doc, &layout, position).is_some();
            if mention || layout.link_at(position, &self.links).is_some() {
                window.set_cursor_style(CursorStyle::PointingHand, &hitbox);
            } else if self.selection.is_some() {
                window.set_cursor_style(CursorStyle::IBeam, &hitbox);
            }
        }
        let links = self.links.clone();
        let layout = Rc::new(layout);
        if let Some(selection) = self.selection.clone() {
            let down_layout = layout.clone();
            let down_hitbox = hitbox.clone();
            let down_selection = selection.clone();
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if event.button != MouseButton::Left {
                    return;
                }
                if phase.capture() && !down_hitbox.is_hovered(window) {
                    if !down_selection.read(cx).range().is_empty() {
                        down_selection.update(cx, |state, cx| {
                            *state = Selection::default();
                            cx.notify();
                        });
                    }
                } else if phase.bubble() && down_hitbox.is_hovered(window) {
                    let offset = down_layout.index_at(event.position - bounds.origin);
                    down_selection.update(cx, |state, cx| {
                        *state = Selection { anchor: offset, end: offset, dragging: true };
                        cx.notify();
                    });
                }
            });
            let move_layout = layout.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase.bubble() && event.pressed_button == Some(MouseButton::Left) && selection.read(cx).dragging {
                    let offset = move_layout.index_at(event.position - bounds.origin);
                    if offset != selection.read(cx).end {
                        selection.update(cx, |state, cx| {
                            state.end = offset;
                            cx.notify();
                        });
                    }
                }
            });
        }
        let selection = self.selection.clone();
        let doc = self.doc.clone();
        let on_mention = self.on_mention.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if !phase.bubble() || event.button != MouseButton::Left {
                return;
            }
            let click = selection.as_ref().is_none_or(|selection| {
                selection.update(cx, |state, _| {
                    let click = state.dragging && state.range().is_empty();
                    state.dragging = false;
                    click
                })
            });
            if click && hitbox.is_hovered(window) {
                let position = event.position - bounds.origin;
                if let Some(url) = layout.link_at(position, &links) {
                    cx.open_url(url);
                } else if let (Some(handler), Some(atom)) = (&on_mention, mention_at(&doc, &layout, position)) {
                    handler(atom, window, cx);
                }
            }
        });
    }
}
