//! Round avatars with initials, the speaking ring and the AFK badge.

use gpui::{div, img, prelude::*, px, App, FontWeight, IntoElement, SharedString, Window};

use super::icon;
use crate::theme::{self, *};

pub fn initials(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    match words.as_slice() {
        [] => String::new(),
        [one] => one.chars().take(2).collect::<String>().to_uppercase(),
        [first, .., last] => format!("{}{}", first.chars().next().unwrap_or(' '), last.chars().next().unwrap_or(' ')).to_uppercase(),
    }
}

/// `Avatar::new("Aroha Ngata").size(32.).speaking(true)`. Shows a picture when given a source,
/// otherwise initials.
#[derive(IntoElement)]
pub struct Avatar {
    name: SharedString,
    size: f32,
    speaking: bool,
    afk: bool,
    image: Option<gpui::ImageSource>,
}

impl Avatar {
    pub fn new(name: impl Into<SharedString>) -> Self {
        Avatar { name: name.into(), size: 32., speaking: false, afk: false, image: None }
    }

    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    /// Draws the green speaking ring.
    pub fn speaking(mut self, speaking: bool) -> Self {
        self.speaking = speaking;
        self
    }

    /// Adds the moon badge.
    pub fn afk(mut self, afk: bool) -> Self {
        self.afk = afk;
        self
    }

    pub fn image(mut self, source: Option<impl Into<gpui::ImageSource>>) -> Self {
        self.image = source.map(Into::into);
        self
    }
}

impl RenderOnce for Avatar {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let size = self.size;
        let face = div()
            .flex()
            .items_center()
            .justify_center()
            .size(px(size))
            .rounded_full()
            .overflow_hidden()
            .bg(muted())
            .border_1()
            .border_color(border())
            .text_size(px((size * 0.38).max(8.)))
            .font_weight(FontWeight::MEDIUM)
            .text_color(foreground())
            .map(|this| match self.image {
                Some(source) => this.child(img(source).size_full().rounded_full()),
                None => this.child(initials(&self.name)),
            });
        let ring = if self.speaking && !self.afk { success() } else { gpui::transparent_black() };
        div().relative().flex_none().p(px(1.)).rounded_full().border_2().border_color(ring).child(face).when(self.afk, |this| {
            this.child(
                div()
                    .absolute()
                    .right(px(-4.))
                    .bottom(px(-4.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(14.))
                    .rounded_full()
                    .border_1()
                    .border_color(border())
                    .bg(theme::field())
                    .child(icon("moon", 9., foreground())),
            )
        })
    }
}
