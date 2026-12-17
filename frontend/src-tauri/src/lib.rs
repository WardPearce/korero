#[cfg(target_os = "android")]
mod android;
mod credentials;
mod shell;
pub mod speech;
mod transport;
mod trust;

#[cfg(desktop)]
mod desktop;
#[cfg(desktop)]
mod screen;

pub(crate) type CommandResult<T> = Result<T, String>;

pub(crate) fn display(error: anyhow::Error) -> String {
    format!("{error:#}")
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    use tauri::Manager;
    use tauri_plugin_deep_link::DeepLinkExt;

    #[cfg(desktop)]
    korero_screen::initialize_capture();

    let platform = serde_json::to_string(std::env::consts::OS).expect("platform name");
    let builder = tauri::Builder::default()
        .append_invoke_initialization_script(format!("window.__KORERO_PLATFORM__ = {platform};"))
        .manage(transport::ServerTransport::default())
        .manage(speech::SpeechState::default())
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let handle = app.handle().clone();
            app.deep_link().on_open_url(move |event| shell::open_links(&handle, event.urls()));
            #[cfg(desktop)]
            desktop::setup(app)?;
            shell::create_window(app)?;
            Ok(())
        })
        .on_page_load(|webview, payload| {
            if webview.label() == "main" && payload.event() == tauri::webview::PageLoadEvent::Started {
                webview.state::<transport::ServerTransport>().close_sockets();
                #[cfg(desktop)]
                webview.state::<screen::ScreenState>().clear();
            }
        });

    #[cfg(target_os = "android")]
    let builder = builder.plugin(tauri_plugin_korero_android::init());

    #[cfg(desktop)]
    let builder = desktop::plugins(builder)
        .manage(screen::ScreenState::default());

    // Only the local main webview receives app command permissions. Links are opened externally.
    let builder = builder.on_window_event(|window, event| {
        if window.label() != "main" {
            return;
        }
        #[cfg(desktop)]
        desktop::window_event(window, event);
    });

    #[cfg(desktop)]
    let builder = builder.invoke_handler(tauri::generate_handler![
        transport::inspect_server, transport::prepare_server, transport::server_request,
        transport::hosted_account_request, transport::socket_open, transport::socket_send, transport::socket_close,
        credentials::credential_read, credentials::credential_write, credentials::credential_delete,
        shell::notify, shell::save_download, shell::external_link, shell::initial_links,
        speech::speech_prepare, speech::speech_speak, speech::speech_cancel, speech::speech_release,
        desktop::window_control, desktop::window_maximized, desktop::set_native_title_bar,
        desktop::get_open_at_login, desktop::set_open_at_login, desktop::configure_shortcuts, desktop::voice_active,
        desktop::update_state, desktop::update_check, desktop::update_install,
        desktop::update_dismiss_prompt, desktop::update_set_automatic,
        screen::screen_capabilities, screen::screen_sources, screen::screen_capture_open,
        screen::screen_capture_close, screen::screen_capture_preview, screen::screen_open_room,
        screen::screen_close_room, screen::screen_signal_reply, screen::screen_publish,
        screen::screen_unpublish, screen::screen_volume, screen::screen_watch, screen::screen_frame,
    ]);
    #[cfg(target_os = "ios")]
    let builder = builder.invoke_handler(tauri::generate_handler![
        transport::inspect_server, transport::prepare_server, transport::server_request,
        transport::hosted_account_request, transport::socket_open, transport::socket_send, transport::socket_close,
        credentials::credential_read, credentials::credential_write, credentials::credential_delete,
        shell::notify, shell::save_download, shell::external_link, shell::initial_links,
        speech::speech_prepare, speech::speech_speak, speech::speech_cancel, speech::speech_release,
    ]);

    #[cfg(target_os = "android")]
    let builder = builder.invoke_handler(tauri::generate_handler![
        transport::inspect_server, transport::prepare_server, transport::server_request,
        transport::hosted_account_request, transport::socket_open, transport::socket_send, transport::socket_close,
        credentials::credential_read, credentials::credential_write, credentials::credential_delete,
        shell::notify, shell::save_download, shell::external_link, shell::initial_links,
        speech::speech_prepare, speech::speech_speak, speech::speech_cancel, speech::speech_release,
        android::android_call_audio,
    ]);

    let app = builder
        .build(tauri::generate_context!())
        .expect("Could not start Kōrero");
    app.run(|app, event| {
        if matches!(event, tauri::RunEvent::Exit) {
            app.state::<transport::ServerTransport>().close_sockets();
            #[cfg(desktop)]
            app.state::<screen::ScreenState>().clear();
        }
    });
}
