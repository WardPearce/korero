use crate::i18n::{t, t_with};
use gpui::{
    div, prelude::*, px, size, AnyWindowHandle, Bounds, Context, FocusHandle, KeyDownEvent, Subscription,
    TitlebarOptions, WeakEntity, Window, WindowBounds, WindowDecorations, WindowOptions,
};

use crate::{app::KoreroApp, theme::{self, *}};

use super::view::Viewer;

pub(super) struct Popout {
    id: usize,
    window: Option<AnyWindowHandle>,
    pub active: bool,
}

struct ScreenWindow {
    app: WeakEntity<KoreroApp>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl ScreenWindow {
    fn new(app: WeakEntity<KoreroApp>, id: usize, parent: AnyWindowHandle, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let handle = window.window_handle();
        let mut subscriptions = vec![
            cx.observe_window_activation(window, move |viewer, window, cx| {
                let _ = viewer.app.update(cx, |app, cx| {
                    if let Some(popout) = app.screen.popout.as_mut().filter(|popout| popout.id == id) {
                        popout.active = window.is_window_active();
                        app.refresh_screen_preview();
                        cx.notify();
                    }
                });
            }),
            cx.on_window_closed(move |cx, closed| {
                if closed == parent.window_id() {
                    cx.defer(move |cx| {
                        let _ = handle.update(cx, |_, window, _| window.remove_window());
                    });
                }
            }),
            cx.on_release(move |viewer, cx| {
                let _ = viewer.app.update(cx, |app, cx| {
                    if app.screen.popout.as_ref().is_some_and(|popout| popout.id == id) {
                        app.screen.popout = None;
                        app.dismiss_popout_fullscreen(handle);
                        app.refresh_screen_preview();
                        cx.notify();
                    }
                });
            }),
        ];
        if let Some(app) = app.upgrade() {
            subscriptions.push(cx.observe(&app, |_, _, cx| cx.notify()));
        }
        Self { app, focus, _subscriptions: subscriptions }
    }
}

impl Render for ScreenWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let panel = self.app.update(cx, |app, cx| {
            theme::apply(app.shown_theme(), app.appearance.glass());
            app.screen_fullscreen(window, cx)
                .or_else(|| app.screen_panel(Viewer::Popout, window.viewport_size().width, window, cx))
        }).ok().flatten();
        div().relative().size_full().flex().flex_col()
            .font_family(FONT_FAMILY).text_size(text_body()).line_height(line_height())
            .bg(background()).text_color(foreground()).track_focus(&self.focus)
            .on_key_down(cx.listener(|viewer, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    let _ = viewer.app.update(cx, |app, cx| app.exit_screen_fullscreen(window, cx));
                }
            }))
            .children(panel)
    }
}

impl KoreroApp {
    pub(super) fn pop_out_screen_shares(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.screen.popout.is_some() {
            self.focus_screen_popout(cx);
            return;
        }
        self.screen.serial += 1;
        let id = self.screen.serial;
        self.screen.popout = Some(Popout { id, window: None, active: false });
        let parent = window.window_handle();
        let app = cx.weak_entity();
        let bounds = Bounds::centered(window.display(cx).map(|display| display.id()), size(px(960.), px(600.)), cx);
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions { title: Some(t("screen.viewer.title").into()), ..Default::default() }),
            window_decorations: Some(WindowDecorations::Server),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(320.), px(240.))),
            app_id: Some("chat.korero.gpui".into()),
            ..Default::default()
        };
        let open = cx.open_window(options, move |window, cx| cx.new(|cx| ScreenWindow::new(app, id, parent, window, cx)));
        cx.spawn(async move |this, cx| {
            let result = open.await;
            let window = result.as_ref().ok().copied().map(AnyWindowHandle::from);
            let accepted = this.update(cx, |app, cx| {
                let Some(popout) = app.screen.popout.as_mut().filter(|popout| popout.id == id) else { return false };
                match result {
                    Ok(_) => {
                        popout.window = window;
                        popout.active = window.and_then(|handle| handle.update(cx, |_, window, _| window.is_window_active()).ok()) == Some(true);
                        app.refresh_screen_preview();
                    }
                    Err(error) => {
                        app.screen.popout = None;
                        app.screen.issue = Some(t_with("native.screen.popout.couldntOpenScreenSharingWindow", &[("error", &error)]));
                    }
                }
                cx.notify();
                true
            }).unwrap_or(false);
            if !accepted {
                if let Some(handle) = window {
                    cx.update(|cx| { let _ = handle.update(cx, |_, window, _| window.remove_window()); });
                }
            }
        }).detach();
        cx.notify();
    }

    pub(super) fn focus_screen_popout(&self, cx: &mut Context<Self>) {
        if let Some(handle) = self.screen.popout.as_ref().and_then(|popout| popout.window) {
            let _ = handle.update(cx, |_, window, _| window.activate_window());
        }
    }

    pub(super) fn close_screen_popout(&mut self, cx: &mut Context<Self>) {
        let Some(popout) = self.screen.popout.take() else { return };
        if let Some(handle) = popout.window {
            self.dismiss_popout_fullscreen(handle);
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
            });
        }
        self.refresh_screen_preview();
        cx.notify();
    }

    fn dismiss_popout_fullscreen(&mut self, handle: AnyWindowHandle) {
        if self.screen.fullscreen.as_ref().is_some_and(|view| view.window == handle.window_id()) {
            self.screen.fullscreen = None;
        }
    }
}
