fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(&[
            "inspect_server", "prepare_server", "server_request", "hosted_account_request",
            "socket_open", "socket_send", "socket_close", "credential_read", "credential_write",
            "credential_delete", "android_call_audio", "notify", "save_download", "external_link", "initial_links",
            "speech_prepare", "speech_speak", "speech_cancel", "speech_release",
            "window_control", "window_maximized", "set_native_title_bar", "get_open_at_login",
            "set_open_at_login", "configure_shortcuts", "voice_active", "update_state",
            "update_check", "update_install", "update_dismiss_prompt", "update_set_automatic",
            "screen_capabilities", "screen_sources", "screen_capture_open", "screen_capture_close",
            "screen_capture_preview", "screen_open_room", "screen_close_room", "screen_signal_reply",
            "screen_publish", "screen_unpublish", "screen_volume", "screen_watch", "screen_frame",
        ])),
    )
    .expect("Could not configure the Kōrero app");
}
