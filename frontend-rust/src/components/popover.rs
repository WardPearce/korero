//! `Popover.svelte`: a floating panel anchored to a trigger, such as the channel header's search
//! and pinned messages buttons or the composer's emoji button.
//!
//! The caller owns whether it is open: pass the content while open, and an `on_close` handler
//! for clicks outside it. The trigger's bounds are remembered in keyed element state so the panel
//! can be placed beside it.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    anchored, canvas, deferred, div, point, prelude::*, px, AnyElement, App, Anchor, Bounds, ElementId, IntoElement, Pixels, Window,
};

use crate::theme::*;

/// The gap between a popover and its trigger.
const OFFSET: Pixels = px(6.);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// Below the trigger, right edges aligned.
    BelowEnd,
    /// Below the trigger, left edges aligned.
    BelowStart,
    /// Above the trigger, right edges aligned.
    AboveEnd,
}

#[derive(IntoElement)]
pub struct Popover {
    id: ElementId,
    trigger: AnyElement,
    content: Option<AnyElement>,
    side: Side,
    width: Pixels,
    on_close: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
}

impl Popover {
    pub fn new(id: impl Into<ElementId>, trigger: impl IntoElement) -> Self {
        Popover { id: id.into(), trigger: trigger.into_any_element(), content: None, side: Side::BelowEnd, width: px(420.), on_close: None }
    }

    /// The panel's content, shown while `Some`.
    pub fn content(mut self, content: Option<AnyElement>) -> Self {
        self.content = content;
        self
    }

    pub fn side(mut self, side: Side) -> Self {
        self.side = side;
        self
    }

    pub fn width(mut self, width: Pixels) -> Self {
        self.width = width;
        self
    }

    /// Called on a mouse press outside the open panel.
    pub fn on_close(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Popover {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let bounds = window.use_keyed_state(self.id.clone(), cx, |_, _| Rc::new(Cell::new(Bounds::<Pixels>::default()))).read(cx).clone();
        let measured = bounds.clone();
        let wrapper = div()
            .relative()
            .flex_none()
            .child(self.trigger)
            .child(canvas(move |area, _, _| measured.set(area), |_, _, _, _| {}).absolute().top_0().left_0().size_full());
        let Some(content) = self.content else { return wrapper };
        let area = bounds.get();
        let bounds = bounds.clone();
        let (corner, position) = match self.side {
            Side::BelowEnd => (Anchor::TopRight, point(area.right(), area.bottom() + OFFSET)),
            Side::BelowStart => (Anchor::TopLeft, point(area.left(), area.bottom() + OFFSET)),
            Side::AboveEnd => (Anchor::BottomRight, point(area.right(), area.top() - OFFSET)),
        };
        let on_close = self.on_close;
        let panel = div()
            .id(self.id)
            .flex()
            .flex_col()
            .w(self.width)
            .overflow_hidden()
            .rounded(radius_lg())
            .border_1()
            .border_color(border())
            .bg(popover())
            .text_color(foreground())
            .shadow(shadow_floating())
            .occlude()
            .when_some(on_close, |panel, on_close| panel.on_mouse_down_out(move |event, window, cx| {
                // The trigger toggles the panel itself.
                if !bounds.get().contains(&event.position) {
                    on_close(window, cx);
                }
            }))
            .child(content);
        wrapper.child(deferred(anchored().anchor(corner).position(position).snap_to_window_with_margin(px(8.)).child(panel)).with_priority(1))
    }
}
