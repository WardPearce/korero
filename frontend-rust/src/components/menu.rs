//! Menus and right-click context menus (`ContextActions.svelte`, `MemberMenu.svelte`).

use crate::i18n::t;
use std::rc::Rc;

use gpui::{
    anchored, deferred, div, prelude::*, px, AnyElement, App, Div, ElementId, FontWeight, Interactivity, IntoElement, MouseButton, Pixels,
    Entity, FocusHandle, MouseDownEvent, Point, SharedString, Stateful, Window,
};

use super::icon;
use crate::theme::*;

type Select = Rc<dyn Fn(&(), &mut Window, &mut App)>;
type OnOpen = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;

/// One row of a [`Menu`].
pub struct MenuItem {
    label: SharedString,
    icon: Option<SharedString>,
    disabled: bool,
    destructive: bool,
    checked: Option<bool>,
    on_select: Option<Select>,
    keep_open: bool,
    submenu: bool,
}

impl MenuItem {
    /// `on_select` takes `cx.listener(|this, _, window, cx| ..)`.
    pub fn new(label: impl Into<SharedString>, on_select: impl Fn(&(), &mut Window, &mut App) + 'static) -> Self {
        MenuItem { label: label.into(), icon: None, disabled: false, destructive: false, checked: None, on_select: Some(Rc::new(on_select)), keep_open: false, submenu: false }
    }

    /// An item that does nothing, shown disabled.
    pub fn inert(label: impl Into<SharedString>) -> Self {
        Self::new(label, |_, _, _| {}).disabled(true)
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

    pub fn keep_open(mut self) -> Self {
        self.keep_open = true;
        self
    }
}

enum MenuEntry {
    Item(MenuItem),
    Heading(SharedString),
    Separator,
    /// Any element, such as a volume slider.
    Custom(AnyElement),
    Submenu(SharedString, Menu),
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

    pub fn submenu(mut self, label: impl Into<SharedString>, menu: Menu) -> Self {
        if !menu.is_empty() {
            self.entries.push(MenuEntry::Submenu(label.into(), menu));
        }
        self
    }

    pub fn group(mut self, heading: impl Into<SharedString>, menu: Menu) -> Self {
        if !menu.is_empty() {
            self = self.separator().heading(heading);
            self.entries.extend(menu.entries);
        }
        self
    }

    pub fn is_empty(&self) -> bool {
        self.entries.iter().all(|e| matches!(e, MenuEntry::Separator))
    }

    /// Called before an item's action, so the menu closes.
    fn on_close(mut self, handler: Rc<dyn Fn(&mut Window, &mut App)>) -> Self {
        self.on_close = Some(handler);
        self
    }

    /// Open long lists in the same floating panel so they fit against either window edge.
    fn section(mut self, state: &Entity<MenuState>, cx: &App) -> Self {
        if let Some(label) = &state.read(cx).section {
            if let Some(index) = self.entries.iter().position(|entry| matches!(entry, MenuEntry::Submenu(name, _) if name == label)) {
                let MenuEntry::Submenu(label, mut menu) = self.entries.remove(index) else { unreachable!() };
                let state = state.clone();
                let mut contents = Menu::new()
                    .item(MenuItem::new(t("common.back"), move |_, _, cx| set_section(&state, None, cx)).icon("arrow-left").keep_open())
                    .separator()
                    .heading(label);
                contents.entries.append(&mut menu.entries);
                return contents;
            }
        }
        for entry in &mut self.entries {
            if let MenuEntry::Submenu(label, _) = entry {
                let (name, state) = (label.clone(), state.clone());
                let mut item = MenuItem::new(label.clone(), move |_, _, cx| set_section(&state, Some(name.clone()), cx)).keep_open();
                item.submenu = true;
                *entry = MenuEntry::Item(item);
            }
        }
        self
    }
}

impl RenderOnce for Menu {
    fn render(mut self, window: &mut Window, _: &mut App) -> impl IntoElement {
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
            .max_h(sizes::MENU_MAX_HEIGHT.min(window.viewport_size().height - px(16.)))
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
                    MenuEntry::Separator => div().flex_none().my(space::XS).h(px(1.)).bg(border()).into_any_element(),
                    MenuEntry::Heading(text) => div()
                        .flex_none()
                        .px(space::MD)
                        .pt(space::SM)
                        .pb(space::XXS)
                        .text_size(text_caption())
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(muted_foreground())
                        .child(text)
                        .into_any_element(),
                    MenuEntry::Custom(element) => div().flex_none().px(space::MD).py(space::SM).child(element).into_any_element(),
                    MenuEntry::Submenu(..) => unreachable!("context menu sections are resolved before rendering"),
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
                            .flex_none()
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
                            .when(item.submenu, |this| this.child(icon("chevron-right", 14., color)))
                            .when(enabled, |this| {
                                let select = item.on_select.unwrap();
                                this.cursor_pointer().hover(|s| s.bg(control_hover())).on_click(move |_, window, cx| {
                                    cx.stop_propagation();
                                    if let Some(close) = close.as_ref().filter(|_| !item.keep_open) {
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
    section: Option<SharedString>,
    focus: FocusHandle,
    previous_focus: Option<FocusHandle>,
}

fn set_section(state: &Entity<MenuState>, section: Option<SharedString>, cx: &mut App) {
    state.update(cx, |state, cx| {
        state.section = section;
        cx.notify();
    });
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
    on_open: Option<OnOpen>,
}

impl ContextMenu {
    pub fn new(id: impl Into<ElementId>) -> Self {
        let id = id.into();
        ContextMenu { base: div().id(id.clone()), id, menu: None, open_on_click: false, on_open: None }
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

    pub fn on_open(mut self, handler: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_open = Some(Box::new(handler));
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
        let state = window.use_keyed_state(self.id.clone(), cx, |_, cx| MenuState {
            position: None,
            section: None,
            focus: cx.focus_handle(),
            previous_focus: None,
        });
        let open_at = {
            let state = state.clone();
            move |position: Point<Pixels>, window: &mut Window, cx: &mut App| state.update(cx, |s, cx| {
                if !s.focus.is_focused(window) {
                    s.previous_focus = window.focused(cx);
                }
                s.position = Some(position);
                s.section = None;
                window.focus(&s.focus, cx);
                cx.notify();
            })
        };
        let close: Rc<dyn Fn(&mut Window, &mut App)> = {
            let state = state.clone();
            Rc::new(move |window, cx: &mut App| state.update(cx, |s, cx| {
                s.position = None;
                let previous = s.previous_focus.take();
                if let Some(previous) = previous.filter(|_| s.focus.is_focused(window)) {
                    window.focus(&previous, cx);
                }
                cx.notify();
            }))
        };
        let position = state.read(cx).position;
        let open_right = open_at.clone();
        let on_open = self.on_open;
        let mut base = self.base.on_mouse_down(MouseButton::Right, move |event, window, cx| {
            cx.stop_propagation();
            if let Some(on_open) = &on_open {
                on_open(event, window, cx);
            }
            open_right(event.position, window, cx);
        });
        if self.open_on_click {
            base = base.on_click(move |event, window, cx| open_at(event.position(), window, cx));
        }
        base.when_some(position, |this, position| {
            let dismiss = close.clone();
            let escape = close.clone();
            let menu = menu.section(&state, cx).on_close(close);
            this.child(
                deferred(
                    anchored().position(position).snap_to_window_with_margin(px(8.)).child(
                        div().id("context-menu-panel").track_focus(&state.read(cx).focus)
                            .on_mouse_down_out(move |_, window, cx| dismiss(window, cx))
                            .on_key_down(move |event, window, cx| {
                                if event.keystroke.key == "escape" {
                                    cx.stop_propagation();
                                    escape(window, cx);
                                }
                            })
                            .child(menu),
                    ),
                )
                .with_priority(2),
            )
        })
    }
}
