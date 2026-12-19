//! Buttons: the shadcn-style `Button` and the square `IconButton`.

use std::rc::Rc;

use gpui::{
    div, prelude::*, px, AnyElement, App, ClickEvent, Div, ElementId, FontWeight, Hsla, Interactivity, IntoElement, SharedString,
    Stateful, Window,
};

use super::{icon, restyle, Tooltip};
use crate::theme::{self, *};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Variant {
    /// Filled with the primary colour.
    Default,
    #[default]
    Outline,
    /// Filled with the secondary colour.
    Secondary,
    Ghost,
    Destructive,
    Link,
}

impl Variant {
    pub fn foreground(self) -> Hsla {
        match self {
            Variant::Default => primary_foreground(),
            Variant::Secondary => secondary_foreground(),
            Variant::Outline | Variant::Ghost => foreground(),
            Variant::Destructive => destructive(),
            Variant::Link => primary(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Size {
    #[default]
    Default,
    Small,
    /// Square, one control-height on each side.
    Icon,
}

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A button. Add a leading icon and label with the builder, or any content with `.child`.
///
/// ```ignore
/// Button::new("save").primary().label("Save").on_click(cx.listener(|this, _, _, cx| this.save(cx)))
/// ```
///
/// `.disabled(true)` dims it and drops the click handler. `.selected(true)` shows the pressed look
/// (`aria-pressed="true"`). Mouse handlers other than click can be added through
/// `InteractiveElement`, and layout tweaks through `Styled`.
#[derive(IntoElement)]
pub struct Button {
    base: Stateful<Div>,
    variant: Variant,
    size: Size,
    icon: Option<SharedString>,
    trailing_icon: Option<SharedString>,
    label: Option<SharedString>,
    icon_color: Option<Hsla>,
    selected: bool,
    disabled: bool,
    tooltip: Option<SharedString>,
    on_click: Option<ClickHandler>,
    children: Vec<AnyElement>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Button {
            base: div().id(id),
            variant: Variant::Outline,
            size: Size::Default,
            icon: None,
            trailing_icon: None,
            label: None,
            icon_color: None,
            selected: false,
            disabled: false,
            tooltip: None,
            on_click: None,
            children: Vec::new(),
        }
    }

    pub fn variant(mut self, variant: Variant) -> Self {
        self.variant = variant;
        self
    }

    pub fn primary(self) -> Self {
        self.variant(Variant::Default)
    }

    pub fn secondary(self) -> Self {
        self.variant(Variant::Secondary)
    }

    pub fn ghost(self) -> Self {
        self.variant(Variant::Ghost)
    }

    pub fn destructive(self) -> Self {
        self.variant(Variant::Destructive)
    }

    pub fn link(self) -> Self {
        self.variant(Variant::Link)
    }

    pub fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }

    pub fn small(self) -> Self {
        self.size(Size::Small)
    }

    /// A leading Lucide icon.
    pub fn icon(mut self, name: impl Into<SharedString>) -> Self {
        self.icon = Some(name.into());
        self
    }

    pub fn trailing_icon(mut self, name: impl Into<SharedString>) -> Self {
        self.trailing_icon = Some(name.into());
        self
    }

    /// Overrides the icon colour, which otherwise follows the variant.
    pub fn icon_color(mut self, color: Hsla) -> Self {
        self.icon_color = Some(color);
        self
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn tooltip(mut self, text: impl Into<SharedString>) -> Self {
        self.tooltip = Some(text.into());
        self
    }

    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl Styled for Button {
    fn style(&mut self) -> &mut gpui::StyleRefinement {
        self.base.style()
    }
}

impl ParentElement for Button {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl InteractiveElement for Button {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.base.interactivity()
    }
}

impl RenderOnce for Button {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let Button { base, variant, size, icon: leading, trailing_icon, label, icon_color, selected, disabled, tooltip, on_click, children } = self;
        let color = variant.foreground();
        let icon_color = icon_color.unwrap_or(color);
        let icon_size = if size == Size::Small { 14. } else if label.is_none() && size == Size::Icon { 18. } else { 16. };
        let element = restyle(base, |base| {
            let base = base
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .gap(space::SM)
                .rounded(radius_lg())
                .border_1()
                .border_color(gpui::transparent_black())
                .text_size(text_small())
                .font_weight(FontWeight::MEDIUM)
                .whitespace_nowrap()
                .text_color(color);
            let base = match size {
                Size::Default => base.h(control_height()).px(space::CONTROL_X),
                Size::Small => base.h(sizes::CONTROL_SMALL).px(space::CONTROL_X).text_size(px(12.8)).rounded(radius_md()),
                Size::Icon => base.size(control_height()),
            };
            let base = match variant {
                Variant::Default => base.bg(primary()),
                Variant::Outline => base.border_color(theme::input()).bg(theme::field()),
                Variant::Secondary => base.bg(secondary()),
                Variant::Ghost => base,
                Variant::Destructive => base.bg(destructive().opacity(0.2)),
                Variant::Link => base.px(px(0.)),
            };
            base.when(selected, |this| this.border_color(primary()).bg(control_selected()))
                .when(disabled, |this| this.opacity(0.5))
        });
        element
            .when(!disabled, |this| {
                this.cursor_pointer().hover(move |s| match variant {
                    Variant::Default | Variant::Secondary => s.opacity(0.92),
                    Variant::Outline | Variant::Ghost => s.bg(control_hover()),
                    Variant::Destructive => s.bg(destructive().opacity(0.3)),
                    Variant::Link => s.underline(),
                })
            })
            .when_some(on_click.filter(|_| !disabled), |this, handler| this.on_click(move |event, window, cx| handler(event, window, cx)))
            .when_some(tooltip, |this, text| this.tooltip(Tooltip::text(text)))
            .when_some(leading, |this, name| this.child(icon(&name, icon_size, icon_color)))
            .when_some(label, |this, label| this.child(label))
            .children(children)
            .when_some(trailing_icon, |this, name| this.child(icon(&name, icon_size, icon_color)))
    }
}

/// `IconButton`: a square outline button holding one icon.
pub struct IconButton;

impl IconButton {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Button {
        Button::new(id).size(Size::Icon).icon(name)
    }
}
