use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use tauri::{AppHandle, Emitter, Manager, WebviewWindowBuilder};
use tauri::ipc::{InvokeBody, Request};
use tauri_plugin_deep_link::DeepLinkExt;
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_opener::OpenerExt;
use url::Url;

use crate::CommandResult;

fn valid_link(url: &Url) -> bool {
    url.scheme() == "korero" && url.as_str().len() <= 4096
}

pub fn open_links(app: &AppHandle, urls: Vec<Url>) {
    let links = urls.into_iter().filter(valid_link).map(|url| url.to_string()).collect::<Vec<_>>();
    if links.is_empty() { return; }
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.set_focus();
    }
    let _ = app.emit_to("main", "korero:links", links);
}

#[tauri::command]
pub fn initial_links(app: AppHandle) -> CommandResult<Vec<String>> {
    let urls = app.deep_link().get_current().map_err(|error| error.to_string())?.unwrap_or_default();
    Ok(urls.into_iter().filter(valid_link).map(|url| url.to_string()).collect())
}

#[tauri::command]
pub fn external_link(app: AppHandle, url: String) -> CommandResult<()> {
    let url = Url::parse(&url).map_err(|error| error.to_string())?;
    if url.as_str().len() > 8192 || !matches!(url.scheme(), "https" | "http" | "mailto")
        || !url.username().is_empty() || url.password().is_some() {
        return Err("Invalid external URL".into());
    }
    app.opener().open_url(url, None::<&str>).map_err(|error| error.to_string())
}

pub fn create_window(app: &tauri::App) -> tauri::Result<()> {
    let config = app.config().app.windows.iter().find(|window| window.label == "main")
        .expect("main window configuration");
    let dev = app.config().build.dev_url.clone().filter(|_| cfg!(debug_assertions));
    let handle = app.handle().clone();
    let popup_handle = handle.clone();
    let window = WebviewWindowBuilder::from_config(app, config)?
        .on_navigation(move |url| {
            let local = match (url.scheme(), url.host_str()) {
                ("tauri", Some("localhost")) | ("http" | "https", Some("tauri.localhost")) => true,
                _ => dev.as_ref().is_some_and(|dev| dev.origin() == url.origin()),
            };
            if !local {
                let _ = external_link(handle.clone(), url.to_string());
            }
            local
        })
        .on_new_window(move |url, _| {
            if url.as_str() == "about:blank" {
                return tauri::webview::NewWindowResponse::Allow;
            }
            let _ = external_link(popup_handle.clone(), url.to_string());
            tauri::webview::NewWindowResponse::Deny
        })
        .build()?;

    #[cfg(target_os = "linux")]
    window.with_webview(|webview| {
        use webkit2gtk::{PermissionRequestExt, SettingsExt, WebViewExt};
        let webview = webview.inner();
        if let Some(settings) = webview.settings() {
            settings.set_enable_media_stream(true);
            settings.set_enable_webrtc(true);
            settings.set_media_playback_requires_user_gesture(false);
        }
        webview.connect_permission_request(|_, request| {
            use webkit2gtk::glib::object::ObjectExt;
            if request.is::<webkit2gtk::UserMediaPermissionRequest>() {
                request.allow();
                return true;
            }
            false
        });
    })?;
    let _ = window;
    Ok(())
}

#[tauri::command]
pub fn notify(
    app: AppHandle,
    title: Option<String>,
    body: Option<String>,
    tag: Option<String>,
    request: Option<bool>,
) -> CommandResult<bool> {
    let notification = app.notification();
    let permission = if request == Some(true) {
        notification.request_permission()
    } else {
        notification.permission_state()
    }.map_err(|error| error.to_string())?;
    if permission != tauri::plugin::PermissionState::Granted { return Ok(false); }
    if let Some(title) = title {
        let mut builder = notification.builder().title(title.chars().take(200).collect::<String>());
        if let Some(body) = body {
            builder = builder.body(body.chars().take(1200).collect::<String>());
        }
        if let Some(tag) = tag {
            let mut hash = DefaultHasher::new();
            tag.hash(&mut hash);
            builder = builder.id((hash.finish() & 0x7fff_ffff) as i32);
        }
        builder.show().map_err(|error| error.to_string())?;
    }
    Ok(true)
}

#[tauri::command]
pub async fn save_download(app: AppHandle, request: Request<'_>) -> CommandResult<()> {
    let name = request.headers().get("korero-filename").ok_or("Missing file name")?
        .to_str().map_err(|error| error.to_string())?;
    use base64::Engine;
    let name = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(name)
        .map_err(|_| "Invalid file name")?;
    let name = String::from_utf8(name).map_err(|_| "Invalid file name")?;
    let name: String = name.chars().take(180).map(|ch| if ch.is_control() || matches!(ch, '/' | '\\') { '_' } else { ch }).collect();
    let name = if matches!(name.trim(), "" | "." | "..") { "download".into() } else { name };
    let InvokeBody::Raw(bytes) = request.body() else { return Err("Expected binary download".into()) };
    if bytes.len() > 64 * 1024 * 1024 { return Err("Download is too large".into()); }
    let (result, selected) = tokio::sync::oneshot::channel();
    app.dialog().file().set_file_name(name).save_file(move |path| { let _ = result.send(path); });
    let Some(path) = selected.await.map_err(|error| error.to_string())? else { return Ok(()) };
    use std::io::Write;
    use tauri_plugin_fs::{FsExt, OpenOptions};
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    app.fs().open(path, options).and_then(|mut file| file.write_all(bytes)).map_err(|error| error.to_string())
}
