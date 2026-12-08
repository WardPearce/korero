//! The native Korero.chat desktop client, built with GPUI.
//!
//! Pages and dialogs mirror the SvelteKit client in `../frontend`. Networking lives in the
//! `korero-client` crate; `state` connects it to the UI. Run with `--demo` (or `--view <page>`)
//! to browse the screens with sample data and no network.

mod app;
mod appearance;
mod appearance_page;
mod data;
mod modals;
mod settings;
mod state;
mod theme;
mod ui;
mod workspace;

use std::borrow::Cow;
use std::path::PathBuf;

use anyhow::Result;
use gpui::{px, size, App, AppContext, Application, AssetSource, Bounds, SharedString, TitlebarOptions, WindowBounds, WindowOptions};

use crate::app::KoreroApp;

/// Loads icons and the logo from `assets/` next to `Cargo.toml`.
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
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets");
    Application::new().with_assets(Assets { base }).run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1440.), px(900.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions { title: Some("Korero.chat".into()), ..Default::default() }),
            window_min_size: Some(size(px(900.), px(560.))),
            app_id: Some("chat.korero.gpui".into()),
            ..Default::default()
        };
        cx.open_window(options, |window, cx| {
            cx.new(|cx| {
                let args: Vec<String> = std::env::args().collect();
                let demo = args.iter().any(|a| a == "--demo" || a == "--view");
                let mut app = KoreroApp::new(demo, window, cx);
                if let Some(view) = args.iter().position(|a| a == "--view").and_then(|i| args.get(i + 1)) {
                    if !app.open_view(view) {
                        eprintln!("unknown view {view:?}; see `KoreroApp::open_view` for the list");
                    }
                }
                app
            })
        })
        .expect("failed to open the Korero window");
        // Closing the window ends the app on every platform, so sessions close cleanly. Linux
        // already stops when the last window closes; elsewhere quit on the next tick, since
        // quitting from inside the platform's close callback re-enters it.
        cx.on_window_closed(|cx| {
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
