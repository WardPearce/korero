use serde::Deserialize;
use serde_json::json;
use tauri::{AppHandle, Manager};
use tauri_plugin_korero_android::AndroidHost;

use crate::CommandResult;

pub async fn credential(app: &AppHandle, command: &str, key: String, value: Option<String>) -> CommandResult<Option<String>> {
    let reply = app.state::<AndroidHost<tauri::Wry>>().request(command, json!({ "key": key, "value": value })).await?;
    Ok(reply["value"].as_str().map(str::to_owned))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AudioAction {
    Playback,
    Microphone,
    Stop,
    Speaker,
    DefaultRoute,
}

#[tauri::command]
pub async fn android_call_audio(app: AppHandle, action: AudioAction) -> CommandResult<()> {
    let (command, options) = match action {
        AudioAction::Playback => ("startCall", json!({ "microphone": false })),
        AudioAction::Microphone => ("startCall", json!({ "microphone": true })),
        AudioAction::Stop => ("stopCall", json!({})),
        AudioAction::Speaker => ("setSpeaker", json!({ "on": true })),
        AudioAction::DefaultRoute => ("setSpeaker", json!({ "on": false })),
    };
    app.state::<AndroidHost<tauri::Wry>>().request(command, options).await?;
    Ok(())
}
