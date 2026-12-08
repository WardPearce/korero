//! A UI-only recreation of the Korero.chat frontend in Rust and GPUI.
//!
//! Pages and dialogs mirror the SvelteKit client in `../frontend`; nothing connects to a server.
//! Appearance settings work and are saved to disk.

mod app;
mod appearance;
mod appearance_page;
mod data;
mod modals;
mod settings;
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
                let mut app = KoreroApp::new(window, cx);
                let args: Vec<String> = std::env::args().collect();
                if let Some(view) = args.iter().position(|a| a == "--view").and_then(|i| args.get(i + 1)) {
                    if !app.open_view(view) {
                        eprintln!("unknown view {view:?}; see `KoreroApp::open_view` for the list");
                    }
                }
                app
            })
        })
        .expect("failed to open the Korero window");
        cx.activate(true);
    });
}
