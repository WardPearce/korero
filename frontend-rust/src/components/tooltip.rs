//! Hover tooltips. GPUI shows a tooltip as a view, so this is a tiny entity.

use gpui::{div, prelude::*, px, AnyView, App, Context, IntoElement, Render, SharedString, Window};

use crate::theme::{border, foreground, popover, radius_md, shadow_floating, space, text_caption};

pub struct Tooltip {
    text: SharedString,
}

impl Tooltip {
    /// A builder for `.tooltip(...)`: `element.tooltip(Tooltip::text("Mute"))`.
    pub fn text(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        let text = text.into();
        move |_, cx| cx.new(|_| Tooltip { text: text.clone() }).into()
    }
}

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .max_w(px(280.))
            .px(space::MD)
            .py(space::XS)
            .rounded(radius_md())
            .border_1()
            .border_color(border())
            .bg(popover())
            .shadow(shadow_floating())
            .text_size(text_caption())
            .text_color(foreground())
            .child(self.text.clone())
    }
}
