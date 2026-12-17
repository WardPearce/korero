//! Menus and right-click context menus (`ContextActions.svelte`, `MemberMenu.svelte`).

use std::rc::Rc;

use gpui::{
    anchored, deferred, div, prelude::*, px, AnyElement, App, Div, ElementId, FontWeight, Interactivity, IntoElement, MouseButton, Pixels,
    Point, SharedString, Stateful, Window,
};

use super::icon;
use crate::theme::*;

type Select = Rc<dyn Fn(&(), &mut Window, &mut App)>;

/// One row of a [`Menu`].
pub struct MenuItem {
    label: SharedString,
    icon: Option<SharedString>,
    disabled: bool,
    destructive: bool,
    checked: Option<bool>,
    on_select: Option<Select>,
}

impl MenuItem {
    /// `on_select` takes `cx.listener(|this, _, window, cx| ..)`.
    pub fn new(label: impl Into<SharedString>, on_select: impl Fn(&(), &mut Window, &mut App) + 'static) -> Self {
        MenuItem { label: label.into(), icon: None, disabled: false, destructive: false, checked: None, on_select: Some(Rc::new(on_select)) }
    }

    /// An item that does nothing, shown disabled.
    pub fn inert(label: impl Into<SharedString>) -> Self {
        MenuItem { label: label.into(), icon: None, disabled: true, destructive: false, checked: None, on_select: None }
    }

    pub fn icon(mut self, name: impl Into<SharedString>) -> Self {
        self.icon = Some(name.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Red text, for destructive actions such as ban or remove.
    pub fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }

    /// Shows a check mark column, ticked when `checked`.
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self
    }
}

pub enum MenuEntry {
    Item(MenuItem),
    Heading(SharedString),
    Separator,
    /// Any element, such as a volume slider.
    Custom(AnyElement),
}

/// A list of actions in a floating panel.
#[derive(Default, IntoElement)]
pub struct Menu {
    entries: Vec<MenuEntry>,
    on_close: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
}

impl Menu {
    pub fn new() -> Self {
        Menu::default()
    }

    pub fn item(mut self, item: MenuItem) -> Self {
        self.entries.push(MenuEntry::Item(item));
        self
    }

    pub fn heading(mut self, text: impl Into<SharedString>) -> Self {
        self.entries.push(MenuEntry::Heading(text.into()));
        self
    }

    /// A separator, unless the menu is empty or already ends with one.
    pub fn separator(mut self) -> Self {
        if !matches!(self.entries.last(), None | Some(MenuEntry::Separator)) {
            self.entries.push(MenuEntry::Separator);
        }
        self
    }

    pub fn custom(mut self, element: impl IntoElement) -> Self {
        self.entries.push(MenuEntry::Custom(element.into_any_element()));
        self
    }

    pub fn is_empty(&self) -> bool {
        self.entries.iter().all(|e| matches!(e, MenuEntry::Separator))
    }

    /// Called before an item's action, so the menu closes.
    pub(crate) fn on_close(mut self, handler: Rc<dyn Fn(&mut Window, &mut App)>) -> Self {
        self.on_close = Some(handler);
        self
    }
}

impl RenderOnce for Menu {
    fn render(mut self, _: &mut Window, _: &mut App) -> impl IntoElement {
        while matches!(self.entries.last(), Some(MenuEntry::Separator)) {
            self.entries.pop();
        }
        let close = self.on_close;
        let has_checks = self.entries.iter().any(|e| matches!(e, MenuEntry::Item(MenuItem { checked: Some(_), .. })));
        div()
            .id("menu")
            .flex()
            .flex_col()
            .min_w(px(180.))
            .max_w(px(320.))
            .max_h(sizes::MENU_MAX_HEIGHT)
            .overflow_y_scroll()
            .p(space::XS)
            .rounded(radius_lg())
            .border_1()
            .border_color(border())
            .bg(popover())
            .shadow(shadow_floating())
            .text_size(text_small())
            .occlude()
            .children(self.entries.into_iter().enumerate().map(|(index, entry)| -> AnyElement {
                match entry {
                    MenuEntry::Separator => div().my(space::XS).h(px(1.)).bg(border()).into_any_element(),
                    MenuEntry::Heading(text) => div()
                        .px(space::MD)
                        .pt(space::SM)
                        .pb(space::XXS)
                        .text_size(text_caption())
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(muted_foreground())
                        .child(text)
                        .into_any_element(),
                    MenuEntry::Custom(element) => div().px(space::MD).py(space::SM).child(element).into_any_element(),
                    MenuEntry::Item(item) => {
                        let enabled = !item.disabled && item.on_select.is_some();
                        let color = if !enabled {
                            muted_foreground()
                        } else if item.destructive {
                            destructive()
                        } else {
                            foreground()
                        };
                        let close = close.clone();
                        div()
                            .id(("menu-item", index))
                            .flex()
                            .items_center()
                            .gap(space::MD)
                            .px(space::MD)
                            .py(space::SM)
                            .rounded(radius_md())
                            .text_color(color)
                            .when(has_checks, |this| {
                                this.child(div().flex_none().size(px(14.)).when(item.checked == Some(true), |this| this.child(icon("check", 14., color))))
                            })
                            .when_some(item.icon, |this, name| this.child(icon(&name, 16., color)))
                            .child(div().flex_1().min_w_0().truncate().child(item.label))
                            .when(enabled, |this| {
                                let select = item.on_select.unwrap();
                                this.cursor_pointer().hover(|s| s.bg(control_hover())).on_click(move |_, window, cx| {
                                    cx.stop_propagation();
                                    if let Some(close) = &close {
                                        close(window, cx);
                                    }
                                    select(&(), window, cx);
                                })
                            })
                            .into_any_element()
                    }
                }
            }))
    }
}

/// Where an open context menu is.
struct MenuState {
    position: Option<Point<Pixels>>,
}

/// Wraps a trigger so right-clicking it (or clicking, with `.open_on_click()`) opens a menu at
/// the pointer. The menu closes on selection or a click elsewhere. With no menu, or an empty
/// one, the trigger works as usual.
///
/// ```ignore
/// ContextMenu::new(("server", index))
///     .child(row)
///     .menu(Menu::new().item(MenuItem::new("Remove server", cx.listener(|this, _, _, cx| ..))))
/// ```
#[derive(IntoElement)]
pub struct ContextMenu {
    base: Stateful<Div>,
    id: ElementId,
    menu: Option<Menu>,
    open_on_click: bool,
}

impl ContextMenu {
    pub fn new(id: impl Into<ElementId>) -> Self {
        let id = id.into();
        ContextMenu { base: div().id(id.clone()), id, menu: None, open_on_click: false }
    }

    pub fn menu(mut self, menu: Menu) -> Self {
        self.menu = Some(menu).filter(|m| !m.is_empty());
        self
    }

    /// Also open on a left click.
    pub fn open_on_click(mut self, open: bool) -> Self {
        self.open_on_click = open;
        self
    }
}

impl Styled for ContextMenu {
    fn style(&mut self) -> &mut gpui::StyleRefinement {
        self.base.style()
    }
}

impl ParentElement for ContextMenu {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.base.extend(elements);
    }
}

impl InteractiveElement for ContextMenu {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.base.interactivity()
    }
}

impl StatefulInteractiveElement for ContextMenu {}

impl RenderOnce for ContextMenu {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Some(menu) = self.menu else { return self.base };
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| MenuState { position: None });
        let open_at = {
            let state = state.clone();
            move |position: Point<Pixels>, cx: &mut App| state.update(cx, |s, cx| {
                s.position = Some(position);
                cx.notify();
            })
        };
        let close: Rc<dyn Fn(&mut Window, &mut App)> = {
            let state = state.clone();
            Rc::new(move |_, cx: &mut App| state.update(cx, |s, cx| {
                s.position = None;
                cx.notify();
            }))
        };
        let position = state.read(cx).position;
        let open_right = open_at.clone();
        let mut base = self.base.on_mouse_down(MouseButton::Right, move |event, _, cx| {
            cx.stop_propagation();
            open_right(event.position, cx);
        });
        if self.open_on_click {
            base = base.on_click(move |event, _, cx| open_at(event.position(), cx));
        }
        base.when_some(position, |this, position| {
            let dismiss = close.clone();
            this.child(
                deferred(
                    anchored().position(position).snap_to_window_with_margin(px(8.)).child(
                        div().on_mouse_down_out(move |_, window, cx| dismiss(window, cx)).child(menu.on_close(close)),
                    ),
                )
                .with_priority(2),
            )
        })
    }
}
