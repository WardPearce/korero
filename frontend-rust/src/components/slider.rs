//! Sliders, meters and progress bars. They only draw; the owner tracks dragging and maps the
//! pointer to a value.

use gpui::{div, prelude::*, px, relative, App, Div, IntoElement, Window};

use crate::theme::*;

fn thumb(value: f32) -> Div {
    div().absolute().left(relative(value)).ml(px(-9.)).size(px(18.)).rounded_full().bg(foreground()).border_2().border_color(primary())
}

/// A horizontal slider. `value` is 0.0..=1.0 along the track.
#[derive(IntoElement)]
pub struct Slider(pub f32);

impl RenderOnce for Slider {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let value = self.0.clamp(0., 1.);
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
                    .child(div().absolute().left_0().top_0().bottom_0().w(relative(value)).rounded_full().bg(primary())),
            )
            .child(thumb(value))
    }
}

/// The activation-level slider (`AudioLevel variant="threshold"`): cut off below the thumb,
/// transmitting above it, with the live level drawn along the track while previewing.
#[derive(IntoElement)]
pub struct ThresholdSlider {
    pub value: f32,
    pub level: Option<f32>,
}

impl RenderOnce for ThresholdSlider {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let value = self.value.clamp(0., 1.);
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
                    .child(div().absolute().left_0().top_0().bottom_0().w(relative(value)).bg(warning().opacity(0.45)))
                    .when_some(self.level, |this, level| {
                        let color = if level >= value { success() } else { warning() };
                        this.child(div().absolute().left_0().top(px(1.)).bottom(px(1.)).w(relative(level.clamp(0., 1.))).rounded_full().bg(color))
                    }),
            )
            .child(thumb(value))
    }
}

/// `AudioMeter`: a live level, green while `active`.
#[derive(IntoElement)]
pub struct Meter {
    pub level: f32,
    pub active: bool,
}

impl RenderOnce for Meter {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .relative()
            .h(px(8.))
            .w_full()
            .rounded_full()
            .overflow_hidden()
            .bg(muted())
            .border_1()
            .border_color(border())
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .bottom_0()
                    .w(relative(self.level.clamp(0., 1.)))
                    .bg(if self.active { success() } else { muted_foreground() }),
            )
    }
}

/// A progress bar, 0.0..=1.0.
#[derive(IntoElement)]
pub struct Progress(pub f32);

impl RenderOnce for Progress {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div().w_full().h(px(8.)).rounded_full().bg(muted()).child(div().h_full().w(relative(self.0.clamp(0., 1.))).rounded_full().bg(primary()))
    }
}

/// `.live-dot`: green while open, amber while cut off.
pub fn live_dot(open: bool) -> Div {
    div().flex_none().size(px(8.)).rounded_full().bg(if open { success() } else { warning() })
}
