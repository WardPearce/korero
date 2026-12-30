//! Badges, unread counts and status dots.

use gpui::{div, prelude::*, px, App, Div, IntoElement, SharedString, Window};

use super::{forward_style, restyle};
use crate::theme::{self, *};

/// A muted pill for role names and member badges (`.member-badge`). `.role()` tints its border
/// with the primary colour.
#[derive(IntoElement)]
pub struct Badge {
    base: Div,
    text: SharedString,
    role: bool,
}

impl Badge {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Badge { base: div(), text: text.into(), role: false }
    }

    pub fn role(mut self, role: bool) -> Self {
        self.role = role;
        self
    }
}

forward_style!(Badge);

impl RenderOnce for Badge {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let role = self.role;
        restyle(self.base, |base| {
            base.flex_none()
                .px(px(5.))
                .rounded(radius_sm())
                .border_1()
                .border_color(if role { theme::mix(primary(), 0.35, border()) } else { border() })
                .bg(muted())
                .text_size(text_caption())
                .line_height(px(17.))
        })
        .child(self.text)
    }
}

/// An unread count in a primary-coloured pill.
#[derive(IntoElement)]
pub struct CountBadge(pub usize);

impl RenderOnce for CountBadge {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .flex_none()
            .min_w(px(18.))
            .px(space::XS)
            .rounded_full()
            .bg(primary())
            .text_color(primary_foreground())
            .text_size(text_caption())
            .text_center()
            .child(self.0.to_string())
    }
}

/// A small status dot (`.connection-dot`): filled green while online, a muted ring otherwise.
#[derive(IntoElement)]
pub struct StatusDot {
    online: bool,
    size: f32,
}

impl StatusDot {
    pub fn new(online: bool) -> Self {
        StatusDot { online, size: 7. }
    }

    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }
}

impl RenderOnce for StatusDot {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let color = if self.online { success() } else { muted_foreground() };
        div().flex_none().size(px(self.size)).rounded_full().border_1().border_color(color).when(self.online, |this| this.bg(color))
    }
}
