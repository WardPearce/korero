//! The composer's frame, as `ChatComposer.svelte` and `RichTextEditor.svelte` draw it: a card
//! across the bottom of the pane, edge to edge, with the reply, edit or recording strip joined to
//! its top and the formatting toolbar and actions under the editor.

use crate::i18n::t;
use std::time::Duration;

use gpui::{div, prelude::*, px, Animation, AnimationExt, AnyElement, Div, FontWeight, SharedString};

use crate::components::Button;
use crate::theme::{self, *};
use crate::ui;

/// What the strip above the editor says.
pub(super) enum Strip {
    Reply { name: String, text: String },
    Editing,
    /// A voice memo is being recorded, for this long.
    Recording(String),
}

/// The strip joined to the top of the composer (`.reply-draft`). `cancel` is the round close
/// button at its end.
pub(super) fn strip(kind: Strip, cancel: Option<Button>) -> Div {
    let recording = matches!(kind, Strip::Recording(_));
    let strong = |text: SharedString| div().flex_none().font_weight(FontWeight::SEMIBOLD).text_color(foreground()).child(text);
    let detail = |text: SharedString| div().min_w_0().truncate().text_color(foreground().opacity(0.65)).child(text);
    let (lead, label): (AnyElement, Div) = match kind {
        Strip::Reply { name, text } => (
            ui::icon("corner-up-left", 14., primary()).flex_none().into_any_element(),
            div().flex().flex_1().items_baseline().gap(space::SM).min_w_0()
                .child(div().flex().flex_none().items_baseline().gap(space::XS).child(t("chat.composer.replyingTo")).child(strong(name.into())))
                .when(!text.is_empty(), |row| row.child(detail(text.into()))),
        ),
        Strip::Editing => (
            ui::icon("pencil", 14., primary()).flex_none().into_any_element(),
            div().flex().flex_1().items_baseline().gap(space::SM).min_w_0()
                .child(strong(t("chat.composer.editing").into())).child(detail(t("chat.composer.editingHint").into())),
        ),
        Strip::Recording(clock) => (
            pulse("recording-dot", div().flex_none().size(px(8.)).rounded_full().bg(destructive()), |dot, opacity| dot.opacity(opacity)),
            div().flex().flex_1().items_baseline().gap(space::SM).min_w_0()
                .child(strong(clock.into())).child(detail(t("chat.composer.voiceMemoRelease").into())),
        ),
    };
    div().relative().flex().items_center().gap(space::SM).min_w_0().min_h(px(34.))
        .pl(px(10.)).pr(px(6.)).py(px(4.))
        .border_t_1().border_color(border())
        .bg(theme::mix(primary(), 0.07, background()))
        .text_size(text_caption()).text_color(muted_foreground())
        .when(!recording, |row| row.child(div().absolute().left_0().top_0().bottom_0().w(px(3.)).bg(primary())))
        .child(lead)
        .child(label)
        .when_some(cancel, |row, cancel| row.child(cancel.ghost().size(crate::components::Size::Small).w(px(24.)).h(px(24.)).px(px(0.)).rounded_full()))
}

/// The composer card: the strip, the editor and the toolbar row.
pub(super) fn card(strip: Option<Div>, editor: impl IntoElement, formatting: impl IntoElement, actions: impl IntoElement, disabled: bool) -> Div {
    div().flex().flex_col().min_w_0().bg(theme::card())
        .when(disabled, |card| card.opacity(0.75))
        .children(strip)
        .child(editor)
        .child(div().flex().flex_wrap().items_center().justify_between().gap(space::XS).p(space::XS)
            .child(formatting)
            .child(div().ml_auto().child(actions)))
}

/// The editor's padded area inside [`card`] (`.tiptap`: `.55rem .7rem`, at least `2.6rem` tall).
pub(super) fn editor_area() -> Div {
    div().min_h(px(41.)).px(px(11.)).py(px(9.))
}

/// Repeats a one-second fade between full and 35% opacity (`recording-pulse`).
pub(super) fn pulse<E: IntoElement + 'static>(id: &'static str, element: E, animate: impl Fn(E, f32) -> E + 'static) -> AnyElement {
    element.with_animation(id, Animation::new(Duration::from_millis(1000)).repeat(), move |element, delta| {
        // 1 → 0.35 → 1 over the cycle, eased like `ease-in-out`.
        let wave = (1. - (delta * std::f32::consts::TAU).cos()) / 2.;
        animate(element, 1. - 0.65 * wave)
    }).into_any_element()
}
