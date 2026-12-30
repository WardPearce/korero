//! Cards and the small text blocks that go in them (`.settings-card`, `.settings-heading`,
//! `.field-hint`, `.notice`, `.form-error`, ...).

use gpui::{div, prelude::*, px, App, Div, FontWeight, IntoElement, SharedString, Window};

use super::{forward_base, icon, restyle};
use crate::theme::{self, *};

/// `.settings-card`: a padded, bordered column. Add content with `.child`.
#[derive(IntoElement)]
pub struct Card {
    base: Div,
}

impl Card {
    pub fn new() -> Self {
        Card { base: div() }
    }
}

forward_base!(Card);

impl RenderOnce for Card {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        restyle(self.base, |base| {
            base.flex()
                .flex_col()
                .flex_none()
                .gap(ui_gap())
                .w_full()
                .min_w_0()
                .p(ui_gap())
                .rounded(radius_lg())
                .border_1()
                .border_color(border())
                .bg(theme::card())
                .shadow(shadow_raised())
        })
    }
}

/// `.settings-card h2`, optionally with a leading icon.
#[derive(IntoElement)]
pub struct CardTitle {
    text: SharedString,
    icon: Option<SharedString>,
}

impl CardTitle {
    pub fn new(text: impl Into<SharedString>) -> Self {
        CardTitle { text: text.into(), icon: None }
    }

    pub fn icon(mut self, name: impl Into<SharedString>) -> Self {
        self.icon = Some(name.into());
        self
    }
}

impl RenderOnce for CardTitle {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let title = div().text_size(text_title()).font_weight(FontWeight::SEMIBOLD).child(self.text);
        match self.icon {
            Some(name) => div().flex().items_center().gap(space::MD).child(icon(&name, 16., foreground())).child(title),
            None => title,
        }
    }
}

/// `.settings-heading`: a title with a hint under it.
#[derive(IntoElement)]
pub struct Heading {
    base: Div,
    title: SharedString,
    hint: Option<SharedString>,
}

impl Heading {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Heading { base: div(), title: title.into(), hint: None }
    }

    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }
}

forward_base!(Heading);

impl RenderOnce for Heading {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        restyle(self.base, |base| base.flex().flex_col().gap(space::XS).flex_1().min_w(px(200.)))
            .child(CardTitle::new(self.title))
            .when_some(self.hint, |this, hint| this.child(Hint::new(hint)))
    }
}

/// `.settings-row`: something on the left, actions on the right, wrapping when narrow.
#[derive(IntoElement)]
pub struct SettingsRow {
    base: Div,
}

impl SettingsRow {
    pub fn new(left: impl IntoElement, right: impl IntoElement) -> Self {
        SettingsRow { base: div().child(left).child(right) }
    }
}

forward_base!(SettingsRow);

impl RenderOnce for SettingsRow {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        restyle(self.base, |base| base.flex().flex_wrap().items_center().justify_between().gap(space::LG))
    }
}

/// `.field-hint`: small muted text.
#[derive(IntoElement)]
pub struct Hint {
    base: Div,
    text: SharedString,
}

impl Hint {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Hint { base: div(), text: text.into() }
    }
}

forward_base!(Hint);

impl RenderOnce for Hint {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        restyle(self.base, |base| base.text_size(text_small()).text_color(muted_foreground())).child(self.text)
    }
}

/// `.section-label`: a small uppercase heading.
#[derive(IntoElement)]
pub struct SectionLabel(pub SharedString);

impl SectionLabel {
    pub fn new(text: impl Into<SharedString>) -> Self {
        SectionLabel(text.into())
    }
}

impl RenderOnce for SectionLabel {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .text_size(text_caption())
            .font_weight(FontWeight::BOLD)
            .text_color(muted_foreground())
            .mb(space::SM)
            .child(self.0.to_uppercase())
    }
}

/// `.notice`: an info strip with an optional icon.
#[derive(IntoElement)]
pub struct Notice {
    base: Div,
    icon: Option<SharedString>,
    text: SharedString,
}

impl Notice {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Notice { base: div(), icon: None, text: text.into() }
    }

    pub fn icon(mut self, name: impl Into<SharedString>) -> Self {
        self.icon = Some(name.into());
        self
    }
}

forward_base!(Notice);

impl RenderOnce for Notice {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        restyle(self.base, |base| {
            base.flex()
                .items_center()
                .gap(space::MD)
                .px(space::LG)
                .py(space::MD)
                .rounded(radius_md())
                .border_1()
                .border_color(border())
                .bg(muted())
                .text_size(text_small())
        })
        .when_some(self.icon, |this, name| this.child(icon(&name, 17., info())))
        .child(self.text)
    }
}

/// `.form-error`: an error message with a red left edge.
#[derive(IntoElement)]
pub struct FormError(pub SharedString);

impl FormError {
    pub fn new(text: impl Into<SharedString>) -> Self {
        FormError(text.into())
    }
}

impl RenderOnce for FormError {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .flex()
            .w_full()
            .rounded(radius_md())
            .overflow_hidden()
            .bg(destructive().opacity(0.1))
            .text_size(text_small())
            .text_color(foreground())
            .child(div().flex_none().w(ACCENT_BAR).bg(destructive()))
            .child(div().flex_1().px(space::CONTROL_X).py(space::SM).child(self.0))
    }
}

/// `.form-status`: a message after a successful action.
#[derive(IntoElement)]
pub struct FormStatus(pub SharedString);

impl FormStatus {
    pub fn new(text: impl Into<SharedString>) -> Self {
        FormStatus(text.into())
    }
}

impl RenderOnce for FormStatus {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div().text_size(text_small()).text_color(success()).child(self.0)
    }
}

/// `.key-display`: monospace text in a box, for fingerprints and public keys.
#[derive(IntoElement)]
pub struct KeyDisplay {
    base: Div,
    text: SharedString,
}

impl KeyDisplay {
    pub fn new(text: impl Into<SharedString>) -> Self {
        KeyDisplay { base: div(), text: text.into() }
    }
}

forward_base!(KeyDisplay);

impl RenderOnce for KeyDisplay {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        restyle(self.base, |base| {
            base.p(space::MD)
                .rounded(radius_md())
                .border_1()
                .border_color(border())
                .bg(theme::field())
                .font_family(MONO_FAMILY)
                .text_size(text_small())
        })
        .child(self.text)
    }
}
