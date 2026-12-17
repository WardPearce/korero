#![cfg(target_os = "android")]

use serde_json::Value;
use tauri::{
    plugin::{Builder, PluginHandle, TauriPlugin},
    Manager, Runtime,
};

pub struct AndroidHost<R: Runtime>(PluginHandle<R>);

impl<R: Runtime> AndroidHost<R> {
    pub async fn request(&self, command: &str, payload: Value) -> Result<Value, String> {
        self.0
            .run_mobile_plugin_async(command, payload)
            .await
            .map_err(|error| error.to_string())
    }
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("korero-android")
        .setup(|app, api| {
            let handle = api.register_android_plugin("app.korero.chat.mobile", "KoreroHost")?;
            app.manage(AndroidHost(handle));
            Ok(())
        })
        .build()
}
