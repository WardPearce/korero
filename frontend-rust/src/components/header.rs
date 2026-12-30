//! Pane headers.

use gpui::{div, prelude::*, App, Div, IntoElement, SharedString, Window};

use super::{forward_base, icon, restyle};
use crate::theme::{self, *};

/// `.workspace-header`: the 70px bar at the top of a pane. Add its pieces with `.child`.
#[derive(IntoElement)]
pub struct WorkspaceHeader {
    base: Div,
}

impl WorkspaceHeader {
    pub fn new() -> Self {
        WorkspaceHeader { base: div() }
    }
}

forward_base!(WorkspaceHeader);

impl RenderOnce for WorkspaceHeader {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        restyle(self.base, |base| {
            base.flex()
                .flex_none()
                .items_center()
                .gap(space::LG)
                .min_h(sizes::HEADER_HEIGHT)
                .p(ui_gap())
                .border_b_1()
                .border_color(border())
        })
    }
}

/// `.heading-icon` / `.dialog-icon`: a 34px tile holding an icon.
#[derive(IntoElement)]
pub struct HeadingIcon(pub SharedString);

impl HeadingIcon {
    pub fn new(name: impl Into<SharedString>) -> Self {
        HeadingIcon(name.into())
    }
}

impl RenderOnce for HeadingIcon {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(sizes::HEADING_ICON)
            .rounded(radius_md())
            .border_1()
            .border_color(border())
            .bg(theme::card())
            .child(icon(&self.0, 19., foreground()))
    }
}
