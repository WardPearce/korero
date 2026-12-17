//! Layout helpers: stacks, the pane divider and the settings-style page.

use gpui::{div, prelude::*, px, AnyElement, App, CursorStyle, Div, FontWeight, IntoElement, SharedString, Window};

use super::{HeadingIcon, WorkspaceHeader};
use crate::theme::*;

/// A column with a gap.
pub fn v_stack(gap: gpui::Pixels) -> Div {
    div().flex().flex_col().gap(gap)
}

/// A row with centred items and a gap.
pub fn h_stack(gap: gpui::Pixels) -> Div {
    div().flex().items_center().gap(gap)
}

/// `.pane-divider`: the 6px bar between panes.
pub fn pane_divider() -> Div {
    div().w(px(6.)).h_full().flex_none().bg(border()).cursor(CursorStyle::ResizeLeftRight).hover(|s| s.bg(foreground()))
}

/// `<main class="room-pane settings-pane">`: a header with an icon, title and optional actions,
/// over a scrolling column. Add the column's content with `.child`.
#[derive(IntoElement)]
pub struct Page {
    id: SharedString,
    icon: SharedString,
    title: SharedString,
    actions: Vec<AnyElement>,
    content: Vec<AnyElement>,
}

impl Page {
    pub fn new(icon: impl Into<SharedString>, title: impl Into<SharedString>) -> Self {
        Page { id: "page-content".into(), icon: icon.into(), title: title.into(), actions: Vec::new(), content: Vec::new() }
    }

    /// The scroll container's ID, so each page keeps its own scroll position.
    pub fn id(mut self, id: impl Into<SharedString>) -> Self {
        self.id = id.into();
        self
    }

    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
}

impl ParentElement for Page {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.content.extend(elements);
    }
}

impl RenderOnce for Page {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(
                WorkspaceHeader::new()
                    .px(px(14.))
                    .child(HeadingIcon::new(self.icon))
                    .child(div().flex_1().text_size(text_heading()).font_weight(FontWeight::SEMIBOLD).child(self.title))
                    .children(self.actions),
            )
            .child(div().id(self.id).flex().flex_col().flex_1().min_h_0().overflow_y_scroll().gap(ui_gap()).p(ui_gap()).children(self.content))
    }
}
