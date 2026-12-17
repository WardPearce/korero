//! Lucide icons, emoji and the wordmark.

use gpui::{div, prelude::*, px, svg, App, Div, Hsla, IntoElement, SharedString, Svg, Window};

use crate::theme::{foreground, primary};

/// A Lucide icon from `assets/icons/<name>.svg`, tinted with `color`.
pub fn icon(name: &str, size: f32, color: Hsla) -> Svg {
    svg().path(SharedString::from(format!("icons/{name}.svg"))).size(px(size)).flex_none().text_color(color)
}

/// An icon as a component: `Icon::new("mic").size(18.).color(destructive())`. Defaults to 16px
/// in the text colour.
#[derive(IntoElement)]
pub struct Icon {
    name: SharedString,
    size: f32,
    color: Option<Hsla>,
}

impl Icon {
    pub fn new(name: impl Into<SharedString>) -> Self {
        Icon { name: name.into(), size: 16., color: None }
    }

    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    pub fn color(mut self, color: Hsla) -> Self {
        self.color = Some(color);
        self
    }
}

impl RenderOnce for Icon {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        icon(&self.name, self.size, self.color.unwrap_or_else(foreground))
    }
}

/// A single emoji, drawn in colour from the Noto Emoji set (see [`crate::emoji`]).
pub fn emoji(text: &str, size: f32) -> gpui::AnyElement {
    crate::emoji::image(text, size)
}

/// The Kōrero wordmark: a monochrome wordmark with the primary-coloured macron on top.
pub fn logo(width: f32) -> Div {
    let height = width * 29. / 126.;
    div()
        .relative()
        .w(px(width))
        .h(px(height))
        .flex_none()
        .child(svg().path("logo-wordmark.svg").absolute().size_full().text_color(foreground()))
        .child(svg().path("logo-macron.svg").absolute().size_full().text_color(primary()))
}
