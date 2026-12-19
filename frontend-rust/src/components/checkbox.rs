//! A checkbox with a label; the whole row toggles.

use std::rc::Rc;

use gpui::{div, prelude::*, App, ElementId, IntoElement, SharedString, Window};

use super::icon;
use crate::theme::{self, *};

#[derive(IntoElement)]
pub struct Checkbox {
    id: ElementId,
    label: SharedString,
    checked: bool,
    disabled: bool,
    on_toggle: Option<Rc<dyn Fn(&bool, &mut Window, &mut App)>>,
}

impl Checkbox {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, checked: bool) -> Self {
        Checkbox { id: id.into(), label: label.into(), checked, disabled: false, on_toggle: None }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Called with the new checked state. Takes `cx.listener(|this, checked: &bool, _, cx| ..)`.
    pub fn on_toggle(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Checkbox {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let checked = self.checked;
        let mark = div().flex().flex_none().items_center().justify_center().size(sizes::CHECKBOX).rounded(gpui::px(5.)).border_1().map(|this| {
            if checked {
                this.bg(primary()).border_color(primary()).child(icon("check", 13., primary_foreground()))
            } else {
                this.border_color(theme::input()).bg(theme::field())
            }
        });
        div()
            .id(self.id)
            .flex()
            .items_center()
            .gap(space::CONTROL_X)
            .w_full()
            .text_size(text_body())
            .when(self.disabled, |this| this.opacity(0.5))
            .when(!self.disabled, |this| this.cursor_pointer())
            .when_some(self.on_toggle.filter(|_| !self.disabled), |this, toggle| this.on_click(move |_, window, cx| toggle(&!checked, window, cx)))
            .child(mark)
            .child(div().flex_1().child(self.label))
    }
}
