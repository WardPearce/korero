//! Lucide icons, emoji and the wordmark.

use gpui::{div, prelude::*, px, svg, Div, Hsla, SharedString, Svg};

use crate::theme::{foreground, primary};

/// A Lucide icon from `assets/icons/<name>.svg`, tinted with `color`.
pub fn icon(name: &str, size: f32, color: Hsla) -> Svg {
    svg().path(SharedString::from(format!("icons/{name}.svg"))).size(px(size)).flex_none().text_color(color)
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
