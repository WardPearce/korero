//! Text inputs and labelled fields. These draw the field; typing is handled by whoever owns
//! the text (`KoreroApp`'s form fields), which tells the input whether it's active.

use gpui::{div, prelude::*, px, AnyElement, App, Div, ElementId, FontWeight, Interactivity, IntoElement, SharedString, Stateful, Window};

use super::{forward_base, restyle};
use crate::theme::{self, *};

/// A one-line text input. Shows `placeholder` in muted text when empty, a caret and primary
/// border while `active`, and a highlight while all its text is `selected`. Click handlers go on
/// through `InteractiveElement`; extra content (an icon) through `.child`.
#[derive(IntoElement)]
pub struct TextInput {
    base: Stateful<Div>,
    value: SharedString,
    placeholder: SharedString,
    active: bool,
    selected: bool,
    leading: Option<AnyElement>,
    children: Vec<AnyElement>,
}

impl TextInput {
    pub fn new(id: impl Into<ElementId>) -> Self {
        TextInput {
            base: div().id(id),
            value: SharedString::default(),
            placeholder: SharedString::default(),
            active: false,
            selected: false,
            leading: None,
            children: Vec::new(),
        }
    }

    pub fn value(mut self, value: impl Into<SharedString>) -> Self {
        self.value = value.into();
        self
    }

    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Something before the text, such as a search icon.
    pub fn leading(mut self, element: impl IntoElement) -> Self {
        self.leading = Some(element.into_any_element());
        self
    }
}

impl Styled for TextInput {
    fn style(&mut self) -> &mut gpui::StyleRefinement {
        self.base.style()
    }
}

impl ParentElement for TextInput {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl InteractiveElement for TextInput {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.base.interactivity()
    }
}

impl RenderOnce for TextInput {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (text, color) = if self.value.is_empty() && !self.active { (self.placeholder, muted_foreground()) } else { (self.value.clone(), foreground()) };
        let active = self.active;
        restyle(self.base, |base| {
            base.flex()
                .items_center()
                .gap(space::MD)
                .h(control_height())
                .w_full()
                .min_w_0()
                .px(space::CONTROL_X)
                .rounded(radius_lg())
                .border_1()
                .border_color(if active { primary() } else { theme::input() })
                .bg(theme::field())
                .text_size(text_small())
                .text_color(color)
                .cursor_text()
        })
        .children(self.leading)
        .child(
            div()
                .flex()
                .items_center()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .when(self.selected && !self.value.is_empty(), |this| this.rounded(px(2.)).bg(primary().opacity(0.35)))
                        .child(text),
                )
                .when(active, |this| this.child(div().flex_none().w(px(1.5)).h(px(16.)).bg(foreground()))),
        )
        .children(self.children)
    }
}

/// A multi-line text box showing `value` or a placeholder.
#[derive(IntoElement)]
pub struct TextArea {
    base: Div,
    value: SharedString,
    placeholder: SharedString,
    rows: usize,
}

impl TextArea {
    pub fn new(value: impl Into<SharedString>, placeholder: impl Into<SharedString>, rows: usize) -> Self {
        TextArea { base: div(), value: value.into(), placeholder: placeholder.into(), rows }
    }
}

forward_base!(TextArea);

impl RenderOnce for TextArea {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (text, color) = if self.value.is_empty() { (self.placeholder, muted_foreground()) } else { (self.value, foreground()) };
        let rows = self.rows;
        restyle(self.base, |base| {
            base.w_full()
                .min_h(px(rows as f32 * 22. + 16.))
                .py(space::MD)
                .px(space::CONTROL_X)
                .rounded(radius_lg())
                .border_1()
                .border_color(theme::input())
                .bg(theme::field())
                .text_size(text_small())
                .text_color(color)
        })
        .child(text)
    }
}

/// A label above its control (`.dialog-form label`).
#[derive(IntoElement)]
pub struct Field {
    base: Div,
    label: SharedString,
    control: AnyElement,
}

impl Field {
    pub fn new(label: impl Into<SharedString>, control: impl IntoElement) -> Self {
        Field { base: div(), label: label.into(), control: control.into_any_element() }
    }
}

forward_base!(Field);

impl RenderOnce for Field {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        restyle(self.base, |base| base.flex().flex_col().gap(space::XS).min_w_0().w_full())
            .child(div().text_size(text_body()).font_weight(FontWeight::MEDIUM).child(self.label))
            .child(self.control)
    }
}
