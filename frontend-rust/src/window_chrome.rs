//! The main window's title bar and development banner.

use crate::i18n::t;
use gpui::{
    div, prelude::*, px, rgb, App, Div, IntoElement, Role, Stateful, Window, WindowControlArea,
    WindowDecorations,
};

use crate::components::{icon, Tooltip};
use crate::theme;

// Match the desktop frontend's platform support. macOS uses AppKit's title bar.
pub const SUPPORTS_TITLE_BAR_PREFERENCE: bool = cfg!(any(
    target_os = "linux",
    target_os = "freebsd",
    target_os = "windows",
));

pub fn decorations(native: bool) -> WindowDecorations {
    if native {
        WindowDecorations::Server
    } else {
        WindowDecorations::Client
    }
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub fn uses_custom_title_bar(window: &Window) -> bool {
    matches!(window.window_decorations(), gpui::Decorations::Client { .. })
}

#[cfg(target_os = "windows")]
pub fn uses_custom_title_bar(window: &Window) -> bool {
    !windows::has_caption(window)
}

#[cfg(not(any(target_os = "linux", target_os = "freebsd", target_os = "windows")))]
pub fn uses_custom_title_bar(_window: &Window) -> bool {
    false
}

pub fn apply_preference(_window: &Window, _native: bool, _cx: &App) {
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    _window.request_decorations(decorations(_native));
    #[cfg(target_os = "windows")]
    windows::apply_caption(_window, _native, _cx);
}

pub fn preference_hint(native: bool, custom_title_bar: bool) -> Option<&'static str> {
    if cfg!(any(target_os = "linux", target_os = "freebsd")) {
        match (native, custom_title_bar) {
            (true, true) => Some(t("native.windowChrome.nativeTitleBarsAreUnavailable")),
            (false, false) => Some(t("native.windowChrome.yourWindowManagerUsesIts")),
            _ => None,
        }
    } else {
        None
    }
}

#[cfg(debug_assertions)]
pub fn development_banner() -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(px(24.))
        .bg(theme::warning())
        .text_color(rgb(0x1a1208))
        .text_size(px(12.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child(t("native.windowChrome.rustDevelopmentBuildNotFor"))
}

pub fn title_bar(window: &mut Window, cx: &mut App) -> Div {
    let controls = window.window_controls();
    let maximized = window.is_maximized();
    let icon_color = theme::muted_foreground();

    div()
        .flex()
        .flex_none()
        .h(px(38.))
        .bg(theme::muted())
        .border_b_1()
        .border_color(theme::border())
        .child(drag_area(window, cx))
        .when(controls.minimize && window.is_minimizable(), |bar| {
            bar.child(caption_button(
                WindowControlArea::Min,
                t("window.minimize"),
                div().w(px(10.)).h(px(1.)).bg(icon_color),
                |window| window.minimize_window(),
            ))
        })
        .when(controls.maximize && window.is_resizable(), |bar| {
            let (label, symbol) = if maximized { (t("window.restore"), "copy") } else { (t("window.maximize"), "square") };
            bar.child(caption_button(
                WindowControlArea::Max,
                label,
                icon(symbol, 14., icon_color),
                toggle_maximize,
            ))
        })
        .child(caption_button(
            WindowControlArea::Close,
            t("window.close"),
            icon("x", 16., icon_color),
            Window::remove_window,
        ))
}

fn caption_button(
    area: WindowControlArea,
    label: &'static str,
    glyph: impl IntoElement,
    activate: fn(&mut Window),
) -> Stateful<Div> {
    let hover_background = if area == WindowControlArea::Close {
        rgb(0xe81123).into()
    } else {
        theme::control_hover()
    };
    let button = div()
        .id(label)
        .role(Role::Button)
        .aria_label(label)
        .focusable()
        .flex()
        .items_center()
        .justify_center()
        .w(px(46.))
        .hover(move |style| style.bg(hover_background))
        .focus_visible(move |style| style.bg(hover_background))
        .tooltip(Tooltip::text(label))
        .child(glyph)
        .on_click(move |event, window, _| {
            // Windows handles mouse clicks in caption hit areas itself.
            if !cfg!(target_os = "windows") || !matches!(event, gpui::ClickEvent::Mouse(_)) {
                activate(window);
            }
        });
    #[cfg(target_os = "windows")]
    let button = button.window_control_area(area);
    button
}

fn toggle_maximize(window: &mut Window) {
    #[cfg(target_os = "windows")]
    if window.is_maximized() {
        windows::restore(window);
        return;
    }
    window.zoom_window();
}

#[cfg(target_os = "windows")]
fn drag_area(_window: &mut Window, _cx: &mut App) -> Div {
    div().flex_1().window_control_area(WindowControlArea::Drag)
}

#[cfg(not(target_os = "windows"))]
fn drag_area(window: &mut Window, cx: &mut App) -> Div {
    use gpui::{MouseButton, MouseUpEvent};
    use std::cell::Cell;

    // Wait for motion before asking the compositor to move, so double clicks still reach us.
    let pressed = window.use_state(cx, |_, _| Cell::new(false));
    let clear_press = {
        let pressed = pressed.clone();
        move |_: &MouseUpEvent, _: &mut Window, cx: &mut App| pressed.read(cx).set(false)
    };
    div()
        .flex_1()
        .on_mouse_down(MouseButton::Left, {
            let pressed = pressed.clone();
            move |event, window, cx| {
                let double_click = event.click_count == 2;
                pressed.read(cx).set(!double_click);
                if double_click && window.window_controls().maximize && window.is_resizable() {
                    window.zoom_window();
                }
            }
        })
        .on_mouse_up(MouseButton::Left, clear_press.clone())
        .on_mouse_up_out(MouseButton::Left, clear_press)
        .on_mouse_move(move |event, window, cx| {
            if pressed.read(cx).replace(false) && event.pressed_button == Some(MouseButton::Left) {
                window.start_window_move();
            }
        })
        .when(window.window_controls().window_menu, |area| {
            area.on_mouse_down(MouseButton::Right, |event, window, _| window.show_window_menu(event.position))
        })
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub fn resize_handles() -> impl Iterator<Item = Div> {
    use gpui::{CursorStyle, MouseButton, ResizeEdge};

    // The compositor decides which resize requests are valid for tiled windows.
    let edge_width = px(5.);
    let corner_size = px(10.);
    let horizontal = || div().left_0().right_0().h(edge_width);
    let vertical = || div().top_0().bottom_0().w(edge_width);
    let corner = || div().size(corner_size);

    [
        (ResizeEdge::Top, CursorStyle::ResizeUpDown, horizontal().top_0()),
        (ResizeEdge::Bottom, CursorStyle::ResizeUpDown, horizontal().bottom_0()),
        (ResizeEdge::Left, CursorStyle::ResizeLeftRight, vertical().left_0()),
        (ResizeEdge::Right, CursorStyle::ResizeLeftRight, vertical().right_0()),
        (ResizeEdge::TopLeft, CursorStyle::ResizeUpLeftDownRight, corner().top_0().left_0()),
        (ResizeEdge::TopRight, CursorStyle::ResizeUpRightDownLeft, corner().top_0().right_0()),
        (ResizeEdge::BottomLeft, CursorStyle::ResizeUpRightDownLeft, corner().bottom_0().left_0()),
        (ResizeEdge::BottomRight, CursorStyle::ResizeUpLeftDownRight, corner().bottom_0().right_0()),
    ]
    .into_iter()
    .map(|(edge, cursor, area)| {
        area.absolute().occlude().cursor(cursor).on_mouse_down(MouseButton::Left, move |_, window, cx| {
            window.start_window_resize(edge);
            cx.stop_propagation();
        })
    })
}

/// Asks the system to keep `window` above other windows. X11 window managers get
/// `_NET_WM_STATE_ABOVE` and Windows gets `HWND_TOPMOST`. macOS windows use `WindowKind::PopUp`
/// instead, and Wayland has no way for a client to ask.
pub fn keep_above(window: &Window) {
    #[cfg(target_os = "windows")]
    windows::keep_above(window);
    #[cfg(target_os = "linux")]
    if let Err(error) = x11::keep_above(window) {
        eprintln!("korero: couldn't keep the call window on top: {error}");
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    let _ = window;
}

#[cfg(target_os = "linux")]
mod x11 {
    use gpui::Window;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{AtomEnum, ClientMessageEvent, ConnectionExt as _, EventMask, PropMode};
    use x11rb::wrapper::ConnectionExt as _;

    pub fn keep_above(window: &Window) -> Result<(), String> {
        let id = match HasWindowHandle::window_handle(window).map_err(|error| error.to_string())?.as_raw() {
            RawWindowHandle::Xcb(handle) => handle.window.get(),
            RawWindowHandle::Xlib(handle) => handle.window as u32,
            // Wayland has no protocol for this.
            _ => return Ok(()),
        };
        let (connection, screen) = x11rb::connect(None).map_err(|error| error.to_string())?;
        let root = connection.setup().roots[screen].root;
        let atom = |name: &str| -> Result<u32, String> {
            Ok(connection.intern_atom(false, name.as_bytes()).map_err(|e| e.to_string())?.reply().map_err(|e| e.to_string())?.atom)
        };
        let (state, above) = (atom("_NET_WM_STATE")?, atom("_NET_WM_STATE_ABOVE")?);
        // Set before the window manager reads it, and ask a running one to apply it now.
        connection.change_property32(PropMode::APPEND, id, state, AtomEnum::ATOM, &[above]).map_err(|e| e.to_string())?;
        // `_NET_WM_STATE_ADD`, the state, no second state, and a normal application as the source.
        let event = ClientMessageEvent::new(32, id, state, [1, above, 0, 1, 0]);
        connection
            .send_event(false, root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, event)
            .map_err(|e| e.to_string())?;
        connection.flush().map_err(|e| e.to_string())
    }
}

#[cfg(target_os = "windows")]
mod windows {
    use std::{io, ptr};

    use gpui::{App, Window};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{
            GetWindowLongW, SetWindowLongW, SetWindowPos, ShowWindowAsync, GWL_STYLE, SWP_FRAMECHANGED,
            SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_RESTORE, WS_CAPTION,
        },
    };

    fn hwnd(window: &Window) -> Option<HWND> {
        match HasWindowHandle::window_handle(window).ok()?.as_raw() {
            RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as HWND),
            _ => None,
        }
    }

    pub fn has_caption(window: &Window) -> bool {
        hwnd(window).is_some_and(|hwnd| unsafe { GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CAPTION == WS_CAPTION })
    }

    pub fn apply_caption(window: &Window, native: bool, cx: &App) {
        let handle = window.window_handle();
        let mut app = cx.to_async();
        // SetWindowPos calls GPUI's resize callback synchronously. Run it with the app unborrowed.
        cx.foreground_executor().spawn(async move {
            let Ok(Some(hwnd)) = handle.update(&mut app, |_, window, _| hwnd(window)) else { return };
            if let Err(error) = set_caption(hwnd, native) {
                eprintln!("korero: failed to change the window title bar: {error}");
            }
            let _ = handle.update(&mut app, |_, window, _| window.refresh());
        }).detach();
    }

    // GPUI's Windows normal window has a resizable frame without WS_CAPTION. Adding that style
    // with GPUI's default (non-transparent) titlebar lets Windows draw the title bar in place.
    fn set_caption(hwnd: HWND, native: bool) -> io::Result<()> {
        let style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) } as u32;
        let new_style = if native { style | WS_CAPTION } else { style & !WS_CAPTION };
        if new_style == style {
            return Ok(());
        }

        if unsafe { SetWindowLongW(hwnd, GWL_STYLE, new_style as i32) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let flags = SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER;
        if unsafe { SetWindowPos(hwnd, ptr::null_mut(), 0, 0, 0, 0, flags) } == 0 {
            let error = io::Error::last_os_error();
            unsafe { SetWindowLongW(hwnd, GWL_STYLE, style as i32) };
            return Err(error);
        }
        Ok(())
    }

    pub fn keep_above(window: &Window) {
        use windows_sys::Win32::UI::WindowsAndMessaging::HWND_TOPMOST;
        if let Some(hwnd) = hwnd(window) {
            unsafe { SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE) };
        }
    }

    pub fn restore(window: &Window) {
        if let Some(hwnd) = hwnd(window) {
            unsafe { ShowWindowAsync(hwnd, SW_RESTORE) };
        }
    }
}
