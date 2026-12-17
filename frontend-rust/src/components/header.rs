//! Pane headers.

use gpui::{div, prelude::*, px, App, Div, FontWeight, IntoElement, SharedString, Window};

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

/// A header's title, with an optional breadcrumb above and subtitle below.
#[derive(IntoElement)]
pub struct HeaderTitle {
    base: Div,
    breadcrumb: Option<SharedString>,
    title: SharedString,
    subtitle: Option<SharedString>,
}

impl HeaderTitle {
    pub fn new(title: impl Into<SharedString>) -> Self {
        HeaderTitle { base: div(), breadcrumb: None, title: title.into(), subtitle: None }
    }

    pub fn breadcrumb(mut self, text: impl Into<SharedString>) -> Self {
        self.breadcrumb = Some(text.into());
        self
    }

    pub fn subtitle(mut self, text: impl Into<SharedString>) -> Self {
        self.subtitle = Some(text.into()).filter(|t: &SharedString| !t.is_empty());
        self
    }
}

forward_base!(HeaderTitle);

impl RenderOnce for HeaderTitle {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        restyle(self.base, |base| base.flex().flex_col().flex_1().min_w_0())
            .when_some(self.breadcrumb, |this, crumb| this.child(div().text_size(text_caption()).text_color(muted_foreground()).truncate().child(crumb)))
            .child(div().text_size(text_heading()).font_weight(FontWeight::SEMIBOLD).line_height(px(24.)).truncate().child(self.title))
            .when_some(self.subtitle, |this, text| this.child(div().truncate().text_size(text_small()).text_color(muted_foreground()).child(text)))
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
