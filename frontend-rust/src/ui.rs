//! Reusable building blocks that stand in for the Svelte frontend's shadcn/bits-ui components and
//! the shared classes in `app.css` (`settings-card`, `workspace-header`, `notice`, ...).
//!
//! Interactive pieces return a `Stateful<Div>` so the caller can attach `on_click` handlers.

use gpui::{
    div, prelude::*, px, svg, Div, ElementId, FontWeight, Hsla, IntoElement,
    SharedString, Stateful, Svg,
};

use crate::theme::{self, *};

// ---------------------------------------------------------------------------------------------
// Icons
// ---------------------------------------------------------------------------------------------

/// A Lucide icon from `assets/icons/<name>.svg`, tinted with `color`.
pub fn icon(name: &str, size: f32, color: Hsla) -> Svg {
    svg()
        .path(SharedString::from(format!("icons/{name}.svg")))
        .size(px(size))
        .flex_none()
        .text_color(color)
}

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

// ---------------------------------------------------------------------------------------------
// Buttons
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    Default,
    Outline,
    Ghost,
    Destructive,
}

impl Variant {
    pub fn foreground(self) -> Hsla {
        match self {
            Variant::Default => primary_foreground(),
            Variant::Outline | Variant::Ghost => foreground(),
            Variant::Destructive => destructive(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Size {
    Default,
    Small,
    Icon,
}

/// A shadcn-style button. Add content with `.child(...)`, or use [`button_with`].
pub fn button(id: impl Into<ElementId>, variant: Variant, size: Size) -> Stateful<Div> {
    let base = button_base(id, size).text_color(variant.foreground());

    match variant {
        Variant::Default => base.bg(primary()).hover(|s| s.opacity(0.92)),
        Variant::Outline => base
            .border_color(theme::input())
            .bg(theme::field())
            .hover(|s| s.bg(control_hover())),
        Variant::Ghost => base.hover(|s| s.bg(control_hover())),
        Variant::Destructive => base
            .bg(destructive().opacity(0.2))
            .hover(|s| s.bg(destructive().opacity(0.3))),
    }
}

/// A button's shape and text without any variant colours or hover style, for
/// callers that supply their own (GPUI panics if `.hover` is set twice).
pub fn button_base(id: impl Into<ElementId>, size: Size) -> Stateful<Div> {
    let base = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .rounded(radius_lg())
        .border_1()
        .border_color(gpui::transparent_black())
        .text_size(text_small())
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .cursor_pointer();

    match size {
        Size::Default => base.h(control_height()).px(px(10.)),
        Size::Small => base.h(px(28.)).px(px(10.)).text_size(px(12.8)).rounded(radius_md()),
        Size::Icon => base.size(control_height()),
    }
}

/// A button with an optional leading icon and a text label.
pub fn button_with(
    id: impl Into<ElementId>,
    variant: Variant,
    leading: Option<&str>,
    label: impl Into<SharedString>,
) -> Stateful<Div> {
    let color = variant.foreground();
    button(id, variant, Size::Default)
        .when_some(leading, |this, name| this.child(icon(name, 16., color)))
        .child(label.into())
}

/// An outline button that shows the `aria-pressed="true"` look when `pressed`.
pub fn toggle_button(id: impl Into<ElementId>, pressed: bool, label: impl Into<SharedString>) -> Stateful<Div> {
    button(id, Variant::Outline, Size::Default)
        .when(pressed, |this| this.border_color(primary()).bg(control_selected()))
        .child(label.into())
}

/// `IconButton`: a square outline button holding one icon.
pub fn icon_button(id: impl Into<ElementId>, name: &str) -> Stateful<Div> {
    button(id, Variant::Outline, Size::Icon).child(icon(name, 18., foreground()))
}

// ---------------------------------------------------------------------------------------------
// Form controls (visual only)
// ---------------------------------------------------------------------------------------------

/// A text input. Shows `value` if present, otherwise `placeholder` in muted text.
pub fn input(value: &str, placeholder: &str) -> Div {
    let (text, color) = if value.is_empty() {
        (placeholder.to_string(), muted_foreground())
    } else {
        (value.to_string(), foreground())
    };
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .h(control_height())
        .w_full()
        .min_w_0()
        .px(px(10.))
        .rounded(radius_lg())
        .border_1()
        .border_color(input_border())
        .bg(theme::field())
        .text_size(text_small())
        .text_color(color)
        .child(div().flex_1().min_w_0().truncate().child(text))
}

fn input_border() -> Hsla {
    theme::input()
}

/// An input that takes keyboard input through `KoreroApp`: shows a caret and a primary ring
/// while `active`, and highlights the text while it's all `selected`. The caller wires the click
/// that activates it.
pub fn text_input(id: impl Into<ElementId>, value: &str, placeholder: &str, active: bool, selected: bool) -> Stateful<Div> {
    // As in a browser, the placeholder stays until something is typed, after the caret.
    let (text, color) = if value.is_empty() {
        (placeholder.to_string(), muted_foreground())
    } else {
        (value.to_string(), foreground())
    };
    let caret = || div().flex_none().w(px(1.5)).h(px(16.)).bg(foreground());
    let caret_first = active && value.is_empty();
    div()
        .id(id)
        .flex()
        .items_center()
        .h(control_height())
        .w_full()
        .min_w_0()
        .px(px(10.))
        .rounded(radius_lg())
        .border_1()
        .border_color(if active { primary() } else { input_border() })
        .bg(theme::field())
        .text_size(text_small())
        .text_color(color)
        .cursor_text()
        .when(caret_first, |this| this.child(caret()))
        .child(
            div()
                .min_w_0()
                .truncate()
                .when(selected && !value.is_empty(), |this| this.rounded(px(2.)).bg(primary().opacity(0.35)))
                .child(text),
        )
        .when(active && !caret_first, |this| this.child(caret()))
}

/// A status message after a successful action (`.form-status`).
pub fn form_status(text: impl Into<SharedString>) -> Div {
    div().text_size(text_small()).text_color(success()).child(text.into())
}

/// An error message with a red left edge (`.form-error`).
pub fn form_error(text: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .w_full()
        .rounded(radius_md())
        .overflow_hidden()
        .bg(destructive().opacity(0.1))
        .text_size(text_small())
        .text_color(foreground())
        .child(div().flex_none().w(ACCENT_BAR).bg(destructive()))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .whitespace_normal()
                .px(px(10.))
                .py(px(6.))
                .child(text.into()),
        )
}

/// A multi-line text area.
pub fn textarea(value: &str, placeholder: &str, rows: usize) -> Div {
    let (text, color) = if value.is_empty() {
        (placeholder.to_string(), muted_foreground())
    } else {
        (value.to_string(), foreground())
    };
    div()
        .w_full()
        .min_h(px(rows as f32 * 22. + 16.))
        .p(px(8.))
        .px(px(10.))
        .rounded(radius_lg())
        .border_1()
        .border_color(input_border())
        .bg(theme::field())
        .text_size(text_small())
        .text_color(color)
        .child(text)
}

/// A labelled field: label text above its control (`.dialog-form label`).
pub fn field(label: impl Into<SharedString>, control: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .min_w_0()
        .w_full()
        .child(div().text_size(text_body()).font_weight(FontWeight::MEDIUM).child(label.into()))
        .child(control)
}

/// A select trigger showing the current value.
pub fn select(id: impl Into<ElementId>, value: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .h(control_height())
        .w_full()
        .min_w_0()
        .px(px(10.))
        .rounded(radius_lg())
        .border_1()
        .border_color(input_border())
        .bg(theme::field())
        .text_size(text_small())
        .cursor_pointer()
        .hover(|s| s.bg(control_hover()))
        .child(div().flex_1().min_w_0().truncate().child(value.into()))
        .child(icon("chevron-down", 16., muted_foreground()))
}

/// `SelectField`: a labelled select.
pub fn select_field(id: impl Into<ElementId>, label: impl Into<SharedString>, value: impl Into<SharedString>) -> Div {
    field(label, select(id, value))
}

/// A checkbox with a label. Clicking anywhere on the row toggles it (wired by the caller).
pub fn checkbox(id: impl Into<ElementId>, label: impl Into<SharedString>, checked: bool) -> Stateful<Div> {
    let mut boxed = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(18.))
        .rounded(px(5.))
        .border_1();
    boxed = if checked {
        boxed.bg(primary()).border_color(primary()).child(icon("check", 13., primary_foreground()))
    } else {
        boxed.border_color(input_border()).bg(theme::field())
    };
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(10.))
        .cursor_pointer()
        .w_full()
        .text_size(text_body())
        .child(boxed)
        .child(div().flex_1().child(label.into()))
}

/// A horizontal slider. `value` is 0.0..=1.0 along the track.
pub fn slider(value: f32) -> Div {
    let value = value.clamp(0., 1.);
    div()
        .relative()
        .h(px(18.))
        .w_full()
        .flex()
        .items_center()
        .child(
            div()
                .relative()
                .w_full()
                .h(px(6.))
                .rounded_full()
                .bg(muted())
                .border_1()
                .border_color(border())
                .child(div().absolute().left_0().top_0().bottom_0().w(gpui::relative(value)).rounded_full().bg(primary())),
        )
        .child(
            div()
                .absolute()
                .left(gpui::relative(value))
                .ml(px(-9.))
                .size(px(18.))
                .rounded_full()
                .bg(foreground())
                .border_2()
                .border_color(primary()),
        )
}

/// The activation-level slider (`AudioLevel variant="threshold"`): cut off below the thumb,
/// transmitting above it, with the live microphone level drawn along the track while previewing.
pub fn threshold_slider(value: f32, level: Option<f32>) -> Div {
    let value = value.clamp(0., 1.);
    div()
        .relative()
        .h(px(18.))
        .w_full()
        .flex()
        .items_center()
        .child(
            div()
                .relative()
                .w_full()
                .h(px(8.))
                .rounded_full()
                .overflow_hidden()
                .bg(success().opacity(0.35))
                .border_1()
                .border_color(border())
                .child(div().absolute().left_0().top_0().bottom_0().w(gpui::relative(value)).bg(warning().opacity(0.45)))
                .when_some(level, |this, level| {
                    let color = if level >= value { success() } else { warning() };
                    this.child(div().absolute().left_0().top(px(1.)).bottom(px(1.)).w(gpui::relative(level.clamp(0., 1.))).rounded_full().bg(color))
                }),
        )
        .child(
            div()
                .absolute()
                .left(gpui::relative(value))
                .ml(px(-9.))
                .size(px(18.))
                .rounded_full()
                .bg(foreground())
                .border_2()
                .border_color(primary()),
        )
}

/// A progress bar.
pub fn progress(value: f32) -> Div {
    div()
        .w_full()
        .h(px(8.))
        .rounded_full()
        .bg(muted())
        .child(div().h_full().w(gpui::relative(value.clamp(0., 1.))).rounded_full().bg(primary()))
}

// ---------------------------------------------------------------------------------------------
// Layout pieces
// ---------------------------------------------------------------------------------------------

/// `.settings-card`
pub fn card() -> Div {
    div()
        .flex()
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
}

/// `.settings-card h2`
pub fn card_title(text: impl Into<SharedString>) -> Div {
    div().text_size(text_title()).font_weight(FontWeight::SEMIBOLD).child(text.into())
}

/// `.field-hint`
pub fn hint_text(text: impl Into<SharedString>) -> Div {
    div().text_size(text_small()).text_color(muted_foreground()).child(text.into())
}

/// `.heading-icon` / `.dialog-icon`: a 34px tile holding an icon.
pub fn heading_icon(name: &str) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(34.))
        .rounded(radius_md())
        .border_1()
        .border_color(border())
        .bg(theme::card())
        .child(icon(name, 19., foreground()))
}

/// `.workspace-header`: the 70px bar at the top of the room pane.
pub fn workspace_header() -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(12.))
        .min_h(px(70.))
        .p(ui_gap())
        .border_b_1()
        .border_color(border())
}

/// A header title block with an optional breadcrumb above it.
pub fn header_title(breadcrumb: Option<&str>, title: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .when_some(breadcrumb, |this, crumb| {
            this.child(div().text_size(text_caption()).text_color(muted_foreground()).truncate().child(crumb.to_string()))
        })
        .child(div().text_size(text_heading()).font_weight(FontWeight::SEMIBOLD).line_height(px(24.)).truncate().child(title.into()))
}

/// A muted pill used for role names and badges (`.member-badge`).
pub fn badge(text: impl Into<SharedString>, role: bool) -> Div {
    div()
        .flex_none()
        .px(px(5.))
        .rounded(radius_sm())
        .border_1()
        .border_color(if role { theme::mix(primary(), 0.35, border()) } else { border() })
        .bg(muted())
        .text_size(text_caption())
        .line_height(px(17.))
        .child(text.into())
}

// ---------------------------------------------------------------------------------------------
// Avatars
// ---------------------------------------------------------------------------------------------

/// A round avatar with initials. `speaking` draws the green ring, `afk` adds the moon badge. For
/// someone on a server, `KoreroApp::account_avatar` adds their profile picture.
pub fn avatar(name: &str, size: f32, speaking: bool, afk: bool) -> crate::components::Avatar {
    crate::components::Avatar::new(name.to_owned()).size(size).speaking(speaking).afk(afk)
}

