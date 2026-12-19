//! `SelectField`'s dropdown: a trigger showing the current value and, while open, its options
//! in a popover under it. It remembers whether it's open itself.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    anchored, canvas, deferred, div, point, prelude::*, px, App, Bounds, Div, ElementId, IntoElement, MouseButton, Pixels, SharedString,
    Window,
};

use super::{forward_style, icon, restyle};
use crate::theme::{self, *};

#[derive(Clone)]
pub struct SelectOption {
    pub label: SharedString,
    pub disabled: bool,
}

impl SelectOption {
    pub fn new(label: impl Into<SharedString>) -> Self {
        SelectOption { label: label.into(), disabled: false }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl<T: Into<SharedString>> From<T> for SelectOption {
    fn from(label: T) -> Self {
        SelectOption::new(label)
    }
}

struct SelectState {
    open: bool,
    bounds: Rc<Cell<Bounds<Pixels>>>,
}

/// ```ignore
/// Select::new("time-format", ["System default", "12-hour", "24-hour"])
///     .selected(Some(index))
///     .on_select(cx.listener(|this, index: &usize, _, cx| ..))
/// ```
///
/// The trigger shows the selected option's label, or `.value(..)` when set (for values that
/// aren't an option, such as a missing device).
#[derive(IntoElement)]
pub struct Select {
    base: Div,
    id: ElementId,
    options: Vec<SelectOption>,
    selected: Option<usize>,
    value: Option<SharedString>,
    disabled: bool,
    on_select: Option<Rc<dyn Fn(&usize, &mut Window, &mut App)>>,
}

impl Select {
    pub fn new<O: Into<SelectOption>>(id: impl Into<ElementId>, options: impl IntoIterator<Item = O>) -> Self {
        Select {
            base: div(),
            id: id.into(),
            options: options.into_iter().map(Into::into).collect(),
            selected: None,
            value: None,
            disabled: false,
            on_select: None,
        }
    }

    pub fn selected(mut self, index: Option<usize>) -> Self {
        self.selected = index;
        self
    }

    /// Overrides the text on the trigger.
    pub fn value(mut self, value: impl Into<SharedString>) -> Self {
        self.value = Some(value.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Called with the chosen option's index.
    pub fn on_select(mut self, handler: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }
}

forward_style!(Select);

impl RenderOnce for Select {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| SelectState { open: false, bounds: Rc::default() });
        let (open, bounds) = {
            let s = state.read(cx);
            (s.open && !self.disabled, s.bounds.clone())
        };
        let set_open = {
            let state = state.clone();
            move |open: bool, cx: &mut App| state.update(cx, |s, cx| {
                if s.open != open {
                    s.open = open;
                    cx.notify();
                }
            })
        };
        let shown = self.value.clone().or_else(|| self.selected.and_then(|i| self.options.get(i)).map(|o| o.label.clone())).unwrap_or_default();
        let measured = bounds.clone();
        let toggle = set_open.clone();
        let disabled = self.disabled;
        let trigger = div()
            .id(self.id.clone())
            .relative()
            .flex()
            .items_center()
            .justify_between()
            .gap(space::MD)
            .h(control_height())
            .w_full()
            .min_w_0()
            .px(space::CONTROL_X)
            .rounded(radius_lg())
            .border_1()
            .border_color(if open { primary() } else { theme::input() })
            .bg(theme::field())
            .text_size(text_small())
            .when(disabled, |this| this.opacity(0.5))
            .when(!disabled, |this| {
                this.cursor_pointer().hover(|s| s.bg(control_hover())).on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    toggle(!open, cx);
                })
            })
            .child(div().flex_1().min_w_0().truncate().child(shown))
            .child(icon("chevron-down", 16., muted_foreground()))
            .child(canvas(move |area, _, _| measured.set(area), |_, _, _, _| {}).absolute().size_full());

        let element = restyle(self.base, |base| base.relative().w_full().min_w_0()).child(trigger);
        if !open {
            return element;
        }
        let area = bounds.get();
        let on_select = self.on_select;
        let selected = self.selected;
        let close = set_open.clone();
        let list = div()
            .id((self.id.clone(), "options"))
            .flex()
            .flex_col()
            .w(area.size.width)
            .max_h(px(280.))
            .overflow_y_scroll()
            .p(space::XS)
            .rounded(radius_lg())
            .border_1()
            .border_color(border())
            .bg(popover())
            .shadow(shadow_floating())
            .occlude()
            .on_mouse_down_out(move |_, _, cx| close(false, cx))
            .children(self.options.into_iter().enumerate().map(|(index, option)| {
                let on_select = on_select.clone();
                let set_open = set_open.clone();
                let current = selected == Some(index);
                div()
                    .id(("option", index))
                    .flex()
                    .items_center()
                    .gap(space::MD)
                    .px(space::MD)
                    .py(space::SM)
                    .rounded(radius_md())
                    .text_size(text_small())
                    .when(current, |this| this.bg(control_selected()))
                    .when(option.disabled, |this| this.text_color(muted_foreground()))
                    .when(!option.disabled, |this| this.cursor_pointer().hover(|s| s.bg(control_hover())))
                    .child(div().flex_1().min_w_0().truncate().child(option.label))
                    .when(current, |this| this.child(icon("check", 14., foreground())))
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        cx.stop_propagation();
                        if !option.disabled {
                            set_open(false, cx);
                            if let Some(on_select) = &on_select {
                                on_select(&index, window, cx);
                            }
                        }
                    })
            }));
        let position = point(area.origin.x, area.origin.y + area.size.height + px(4.));
        element.child(deferred(anchored().position(position).snap_to_window_with_margin(px(8.)).child(list)).with_priority(1))
    }
}
