use std::collections::HashMap;
use std::sync::{atomic::{AtomicBool, Ordering}, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{
    menu::{Menu, MenuItem}, tray::TrayIconBuilder, App, AppHandle, Builder, Emitter, Manager,
    State, UserAttentionType, WebviewWindow, Window, WindowEvent, Wry,
};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::CommandResult;

#[derive(Default)]
struct Desktop {
    tray: AtomicBool,
    voice_active: AtomicBool,
    held: Mutex<HashMap<String, bool>>,
}

pub fn plugins(builder: Builder<Wry>) -> Builder<Wry> {
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
        if let Some(window) = app.get_webview_window("main") {
            let _ = show(&window);
        }
    }));
    let builder = if shortcuts_supported() {
        builder.plugin(tauri_plugin_global_shortcut::Builder::new().build())
    } else {
        builder
    };
    builder.manage(Desktop::default())
        .plugin(tauri_plugin_autostart::Builder::new().build())
}

fn show(window: &WebviewWindow) -> tauri::Result<()> {
    window.show()?;
    window.unminimize()?;
    window.set_focus()
}

pub fn setup(app: &mut App) -> tauri::Result<()> {
    #[cfg(target_os = "linux")]
    {
        use tauri_plugin_deep_link::DeepLinkExt;
        if let Err(error) = app.deep_link().register_all() {
            log::warn!("Could not register invitation links: {error}");
        }
    }
    let open = MenuItem::with_id(app, "open", "Open Korero.chat", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Korero.chat", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &quit])?;
    let mut tray = TrayIconBuilder::with_id("korero").menu(&menu).tooltip("Korero.chat")
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => { if let Some(window) = app.get_webview_window("main") { let _ = show(&window); } }
            "quit" => app.exit(0),
            _ => {}
        });
    if let Some(icon) = app.default_window_icon() { tray = tray.icon(icon.clone()); }
    match tray.build(app) {
        Ok(_) => app.state::<Desktop>().tray.store(true, Ordering::Relaxed),
        Err(error) => log::warn!("System tray unavailable: {error}"),
    }
    let updates = Updates::new(app.handle());
    if updates.current.lock().unwrap().view.supported {
        app.handle().plugin(tauri_plugin_updater::Builder::new().build())?;
    }
    app.manage(updates);
    let handle = app.handle().clone();
    tauri::async_runtime::spawn(async move {
        let updates = handle.state::<Updates>();
        if !updates.current.lock().unwrap().view.supported { return; }
        check_updates(&handle, &updates, true).await;
        loop {
            tokio::time::sleep(Duration::from_secs(6 * 60 * 60)).await;
            if updates.current.lock().unwrap().view.automatic {
                check_updates(&handle, &updates, false).await;
            }
        }
    });
    Ok(())
}

pub fn window_event(window: &Window, event: &WindowEvent) {
    match event {
        WindowEvent::CloseRequested { api, .. } => {
            let desktop = window.state::<Desktop>();
            if desktop.tray.load(Ordering::Relaxed) && desktop.voice_active.load(Ordering::Relaxed) {
                api.prevent_close();
                let _ = window.hide();
            } else {
                window.state::<crate::screen::ScreenState>().clear();
                window.state::<crate::transport::ServerTransport>().close_sockets();
            }
        }
        WindowEvent::Resized(_) => {
            let _ = window.emit_to("main", "korero:window-state", serde_json::json!({
                "maximized": window.is_maximized().unwrap_or(false),
            }));
        }
        _ => {}
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WindowAction { Minimize, Maximize, Close, Attention, Focus }

#[tauri::command]
pub fn window_control(window: WebviewWindow, action: WindowAction) -> CommandResult<()> {
    (|| match action {
        WindowAction::Minimize => window.minimize(),
        WindowAction::Maximize => if window.is_maximized()? { window.unmaximize() } else { window.maximize() },
        WindowAction::Close => window.close(),
        WindowAction::Attention => window.request_user_attention(Some(UserAttentionType::Informational)),
        WindowAction::Focus => show(&window),
    })().map_err(|error| error.to_string())
}

#[tauri::command]
pub fn window_maximized(window: WebviewWindow) -> CommandResult<bool> {
    window.is_maximized().map_err(|error| error.to_string())
}

#[tauri::command]
pub fn set_native_title_bar(window: WebviewWindow, enabled: bool) -> CommandResult<()> {
    window.set_decorations(enabled || cfg!(target_os = "macos")).map_err(|error| error.to_string())
}

#[tauri::command]
pub fn get_open_at_login(app: AppHandle) -> CommandResult<bool> {
    app.autolaunch().is_enabled().map_err(|error| error.to_string())
}

#[tauri::command]
pub fn set_open_at_login(app: AppHandle, enabled: bool) -> CommandResult<()> {
    let autostart = app.autolaunch();
    (if enabled { autostart.enable() } else { autostart.disable() }).map_err(|error| error.to_string())
}

#[tauri::command]
pub fn voice_active(active: bool, window: WebviewWindow) {
    window.state::<Desktop>().voice_active.store(active, Ordering::Relaxed);
}

fn shortcuts_supported() -> bool {
    !cfg!(target_os = "linux") || (
        std::env::var_os("WAYLAND_DISPLAY").is_none() && std::env::var_os("DISPLAY").is_some()
    )
}

#[derive(Serialize)]
pub struct ShortcutResult {
    supported: bool,
    registered: Vec<String>,
    errors: HashMap<String, String>,
}

#[tauri::command]
pub fn configure_shortcuts(app: AppHandle, shortcuts: Vec<String>) -> CommandResult<ShortcutResult> {
    if shortcuts.len() > 16 { return Err("Too many shortcuts".into()); }
    let supported = shortcuts_supported();
    let mut result = ShortcutResult { supported, registered: Vec::new(), errors: HashMap::new() };
    if !supported { return Ok(result); }
    let desktop = app.state::<Desktop>();
    for (shortcut, pressed) in desktop.held.lock().unwrap().drain() {
        if pressed {
            let _ = app.emit_to("main", "korero:shortcut", serde_json::json!({ "shortcut": shortcut, "pressed": false }));
        }
    }
    let manager = app.global_shortcut();
    manager.unregister_all().map_err(|error| error.to_string())?;
    for name in shortcuts {
        if name.len() > 64 || name.contains("Mouse") { continue; }
        let Ok(shortcut) = name.parse::<Shortcut>() else { continue; };
        let accelerator = name.clone();
        match manager.on_shortcut(shortcut, move |app, _, event| {
            let pressed = event.state == ShortcutState::Pressed;
            let desktop = app.state::<Desktop>();
            let previous = desktop.held.lock().unwrap().insert(accelerator.clone(), pressed);
            if previous == Some(pressed) { return; }
            let _ = app.emit_to("main", "korero:shortcut", serde_json::json!({ "shortcut": accelerator, "pressed": pressed }));
        }) {
            Ok(()) => result.registered.push(name),
            Err(error) => { result.errors.insert(name, error.to_string()); }
        }
    }
    Ok(result)
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateView {
    supported: bool,
    version: String,
    automatic: bool,
    status: &'static str,
    available_version: Option<String>,
    prompt: bool,
}

struct UpdateData {
    view: UpdateView,
    update: Option<Update>,
    download: Option<Vec<u8>>,
}

pub struct Updates {
    current: Mutex<UpdateData>,
    operation: tokio::sync::Mutex<()>,
}

impl Updates {
    fn new(app: &AppHandle) -> Self {
        let supported = !cfg!(debug_assertions) && app.config().plugins.0.get("updater")
            .is_some_and(|value| value["pubkey"].as_str().is_some_and(|key| !key.is_empty())
                && value["endpoints"].as_array().is_some_and(|urls| !urls.is_empty()));
        let automatic = update_path(app).ok().and_then(|path| std::fs::read_to_string(path).ok()).as_deref() == Some("true");
        Self {
            current: Mutex::new(UpdateData {
                view: UpdateView {
                    supported, version: app.package_info().version.to_string(), automatic,
                    status: "idle", available_version: None, prompt: false,
                },
                update: None,
                download: None,
            }),
            operation: tokio::sync::Mutex::new(()),
        }
    }

    fn change(&self, app: &AppHandle, edit: impl FnOnce(&mut UpdateData)) {
        let view = {
            let mut data = self.current.lock().unwrap();
            edit(&mut data);
            data.view.clone()
        };
        let _ = app.emit_to("main", "korero:update-state", view);
    }
}

fn update_path(app: &AppHandle) -> CommandResult<std::path::PathBuf> {
    app.path().app_config_dir().map(|path| path.join("automatic-updates")).map_err(|error| error.to_string())
}

async fn check_updates(app: &AppHandle, updates: &Updates, launch: bool) {
    let Ok(_operation) = updates.operation.try_lock() else { return; };
    {
        let data = updates.current.lock().unwrap();
        if !data.view.supported || data.download.is_some() { return; }
    }
    updates.change(app, |data| {
        data.view.status = "checking";
        data.view.prompt = false;
        data.view.available_version = None;
        data.update = None;
    });
    let result = match app.updater() {
        Ok(updater) => updater.check().await,
        Err(error) => Err(error),
    };
    let update = match result {
        Ok(Some(update)) => update,
        Ok(None) => { updates.change(app, |data| data.view.status = "current"); return; }
        Err(error) => {
            log::warn!("Update check failed: {error}");
            updates.change(app, |data| data.view.status = "checkFailed");
            return;
        }
    };
    updates.change(app, |data| {
        data.view.status = "available";
        data.view.available_version = Some(update.version.clone());
        data.view.prompt = launch && !data.view.automatic;
        data.update = Some(update.clone());
    });
    if updates.current.lock().unwrap().view.automatic {
        let _ = download_update(app, updates, &update).await;
    }
}

async fn download_update(app: &AppHandle, updates: &Updates, update: &Update) -> bool {
    updates.change(app, |data| data.view.status = "downloading");
    match update.download(|_, _| {}, || {}).await {
        Ok(bytes) => {
            updates.change(app, |data| {
                data.download = Some(bytes);
                data.view.status = "ready";
                data.view.prompt = true;
            });
            true
        }
        Err(error) => {
            log::warn!("Update download failed: {error}");
            updates.change(app, |data| data.view.status = "downloadFailed");
            false
        }
    }
}

#[tauri::command]
pub fn update_state(updates: State<'_, Updates>) -> UpdateView {
    updates.current.lock().unwrap().view.clone()
}

#[tauri::command]
pub async fn update_check(app: AppHandle, updates: State<'_, Updates>) -> CommandResult<()> {
    check_updates(&app, &updates, false).await;
    Ok(())
}

#[tauri::command]
pub fn update_dismiss_prompt(app: AppHandle, updates: State<'_, Updates>) {
    updates.change(&app, |data| data.view.prompt = false);
}

#[tauri::command]
pub async fn update_set_automatic(app: AppHandle, updates: State<'_, Updates>, enabled: bool) -> CommandResult<()> {
    let path = update_path(&app)?;
    tokio::fs::create_dir_all(path.parent().ok_or("Missing update settings directory")?).await.map_err(|error| error.to_string())?;
    tokio::fs::write(path, if enabled { "true" } else { "false" }).await.map_err(|error| error.to_string())?;
    updates.change(&app, |data| data.view.automatic = enabled);
    if enabled { check_updates(&app, &updates, false).await; }
    Ok(())
}

#[tauri::command]
pub async fn update_install(app: AppHandle, updates: State<'_, Updates>) -> CommandResult<()> {
    let Ok(_operation) = updates.operation.try_lock() else { return Ok(()); };
    let update = updates.current.lock().unwrap().update.clone().ok_or("No update is available")?;
    let needs_download = updates.current.lock().unwrap().download.is_none();
    if needs_download && !download_update(&app, &updates, &update).await { return Ok(()); }
    let bytes = updates.current.lock().unwrap().download.take().ok_or("No downloaded update")?;
    updates.change(&app, |data| data.view.status = "installing");
    let outcome = tauri::async_runtime::spawn_blocking(move || (update.install(&bytes), bytes))
        .await.map_err(|error| error.to_string())?;
    if let (Err(error), bytes) = outcome {
        updates.change(&app, |data| {
            data.view.status = "installFailed";
            data.download = Some(bytes);
        });
        return Err(error.to_string());
    }
    app.restart();
}
