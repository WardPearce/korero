//! `Modal.svelte`: a dialog over a dimmed backdrop.

use crate::i18n::t;
use std::rc::Rc;

use gpui::{div, prelude::*, px, relative, AnyElement, App, Div, Interactivity, IntoElement, MouseButton, SharedString, Stateful, Window};

use super::{HeadingIcon, IconButton};
use crate::theme::{self, *};

type Dismiss = Rc<dyn Fn(&mut Window, &mut App)>;

/// A centred dialog with an optional icon, a title, a description and a body (`.child`).
///
/// With `.on_dismiss`, it shows a close button and closes on a backdrop click; leave it out for
/// dialogs that must be completed. Mouse handlers added through `InteractiveElement` go on the
/// backdrop, which covers the window, so drags that leave the dialog are still seen.
#[derive(IntoElement)]
pub struct Dialog {
    backdrop: Stateful<Div>,
    icon: Option<SharedString>,
    title: SharedString,
    description: Option<SharedString>,
    width: gpui::Pixels,
    on_dismiss: Option<Dismiss>,
    body: Vec<AnyElement>,
}

impl Dialog {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Dialog {
            backdrop: div().id("dialog-backdrop"),
            icon: None,
            title: title.into(),
            description: None,
            width: sizes::DIALOG_WIDTH,
            on_dismiss: None,
            body: Vec::new(),
        }
    }

    pub fn icon(mut self, name: Option<impl Into<SharedString>>) -> Self {
        self.icon = name.map(Into::into);
        self
    }

    pub fn description(mut self, text: Option<impl Into<SharedString>>) -> Self {
        self.description = text.map(Into::into);
        self
    }

    pub fn width(mut self, width: gpui::Pixels) -> Self {
        self.width = width;
        self
    }

    /// Makes the dialog dismissible: the close button and backdrop call `handler`.
    pub fn on_dismiss(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(handler));
        self
    }
}

impl ParentElement for Dialog {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.body.extend(elements);
    }
}

impl InteractiveElement for Dialog {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.backdrop.interactivity()
    }
}

impl RenderOnce for Dialog {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let dismiss = self.on_dismiss;
        let heading = div()
            .flex()
            .items_center()
            .gap(space::MD)
            .when_some(self.icon, |this, name| this.child(HeadingIcon::new(name)))
            .child(div().flex_1().text_size(px(18.)).font_weight(gpui::FontWeight::SEMIBOLD).child(self.title))
            .when_some(dismiss.clone(), |this, dismiss| {
                this.child(IconButton::new("dialog-close", "x").tooltip(t("native.components.dialog.close")).on_click(move |_, window, cx| dismiss(window, cx)))
            });
        let panel = div()
            .id("dialog")
            .flex()
            .flex_col()
            .w(self.width)
            .max_w(relative(0.92))
            .max_h(relative(0.9))
            .overflow_y_scroll()
            .p(space::XL)
            .rounded(radius_xl())
            .border_1()
            .border_color(border())
            .bg(popover())
            .shadow(shadow_floating())
            // Clicks inside the dialog don't reach the backdrop.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(heading)
            .map(|this| match self.description {
                Some(text) => this.child(div().mt(space::MD).mb(space::XL).text_color(muted_foreground()).child(text)),
                None => this.child(div().h(space::LG)),
            })
            .children(self.body);
        self.backdrop
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme::black(0.55))
            .occlude()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                if let Some(dismiss) = &dismiss {
                    dismiss(window, cx);
                }
            })
            .child(panel)
    }
}

/// `.dialog-actions`: right-aligned buttons.
pub struct DialogActions;

impl DialogActions {
    #[allow(clippy::new_ret_no_self)]
    pub fn new() -> Div {
        div().flex().flex_wrap().justify_end().gap(space::MD)
    }
}
