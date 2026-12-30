//! The native Korero.chat desktop client, built with GPUI.
//!
//! Pages and dialogs mirror the SvelteKit client in `../frontend`. Networking lives in the
//! `korero-client` crate; `state` connects it to the UI. Run with `--demo` (or `--view <page>`)
//! to browse the screens with sample data and no network.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod components;
mod appearance;
mod appearance_page;
mod autostart;
mod call_window;
mod data;
mod emoji;
mod global_keys;
mod i18n;
mod modals;
mod rich_text;
#[cfg(feature = "screen-share")]
mod screen;
mod settings;
mod state;
mod theme;
mod ui;
mod update;
mod window_chrome;
mod workspace;

use std::borrow::Cow;
use std::path::PathBuf;

use anyhow::Result;
use gpui::{px, size, App, AppContext, AssetSource, Bounds, SharedString, TitlebarOptions, WindowBounds, WindowOptions};

use crate::app::KoreroApp;
use crate::appearance::Appearance;

/// Loads the packaged assets beside the executable, or the source assets in development.
struct Assets {
    base: PathBuf,
}

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(std::fs::read(self.base.join(path)).ok().map(Cow::Owned))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(std::fs::read_dir(self.base.join(path))?
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok().map(SharedString::from))
            .collect())
    }
}

fn main() {
    #[cfg(feature = "screen-share")]
    korero_screen::initialize_capture();
    let base = std::env::current_exe().ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("assets")))
        .filter(|assets| assets.is_dir())
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets"));
    gpui_platform::application().with_assets(Assets { base }).run(|cx: &mut App| {
        cx.set_app_identity("chat.korero.gpui", "Korero.chat");
        rich_text::editor::bind_keys(cx);
        cx.on_system_notification_response(|response, cx| {
            cx.activate(true);
            if let Some(window) = cx.windows().into_iter().next() {
                let _ = window.update(cx, |_, window, _| window.activate_window());
            }
            cx.dismiss_system_notification(&response.tag).detach();
        });
        let appearance = Appearance::load();
        let bounds = Bounds::centered(None, size(px(1440.), px(900.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions { title: Some("Korero.chat".into()), ..Default::default() }),
            window_decorations: Some(window_chrome::decorations(appearance.native_title_bar)),
            window_min_size: Some(size(px(900.), px(560.))),
            app_id: Some("chat.korero.gpui".into()),
            ..Default::default()
        };
        let opened = cx.open_window(options, move |window, cx| {
            #[cfg(target_os = "windows")]
            window_chrome::apply_preference(window, appearance.native_title_bar, cx);
            cx.new(|cx| {
                let args: Vec<String> = std::env::args().collect();
                let demo = args.iter().any(|a| a == "--demo" || a == "--view");
                let mut app = KoreroApp::new(demo, appearance, window, cx);
                if let Some(view) = args.iter().position(|a| a == "--view").and_then(|i| args.get(i + 1)) {
                    if !app.open_view(view) {
                        eprintln!("unknown view {view:?}; see `KoreroApp::open_view` for the list");
                    }
                }
                app
            })
        });
        cx.spawn(async move |_| {
            if let Err(error) = opened.await {
                eprintln!("korero: failed to open the Korero window: {error:#}");
                std::process::exit(1);
            }
        })
        .detach();
        // Closing the window ends the app on every platform, so sessions close cleanly. Linux
        // already stops when the last window closes; elsewhere quit on the next tick, since
        // quitting from inside the platform's close callback re-enters it.
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.spawn(async |cx| {
                    let _ = cx.update(|cx| cx.quit());
                })
                .detach();
            }
        })
        .detach();
        cx.activate(true);
    });
}
