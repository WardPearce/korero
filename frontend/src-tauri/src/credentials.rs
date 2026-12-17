use tauri::AppHandle;

use crate::CommandResult;

fn validate(key: &str) -> CommandResult<()> {
    if key == "identity" || key == "hosted" || (key.len() == 73 && key.starts_with("password:")
        && key[9..].bytes().all(|byte| byte.is_ascii_hexdigit()))
    {
        Ok(())
    } else {
        Err("Invalid credential identifier".into())
    }
}

#[cfg(not(target_os = "android"))]
fn entry(key: &str) -> CommandResult<keyring::Entry> {
    keyring::Entry::new("app.korero.chat", key).map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn credential_read(app: AppHandle, key: String) -> CommandResult<Option<String>> {
    validate(&key)?;
    #[cfg(not(target_os = "android"))]
    {
        let _ = app;
        tauri::async_runtime::spawn_blocking(move || match entry(&key)?.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(error.to_string()),
        }).await.map_err(|error| error.to_string())?
    }
    #[cfg(target_os = "android")]
    return crate::android::credential(&app, "readCredential", key, None).await;
}

#[tauri::command]
pub async fn credential_write(app: AppHandle, key: String, value: String) -> CommandResult<()> {
    validate(&key)?;
    if value.is_empty() || value.len() > 2048 {
        return Err("Invalid credential value".into());
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = app;
        tauri::async_runtime::spawn_blocking(move || entry(&key)?.set_password(&value).map_err(|error| error.to_string()))
            .await.map_err(|error| error.to_string())?
    }
    #[cfg(target_os = "android")]
    return crate::android::credential(&app, "writeCredential", key, Some(value)).await.map(|_| ());
}

#[tauri::command]
pub async fn credential_delete(app: AppHandle, key: String) -> CommandResult<()> {
    validate(&key)?;
    #[cfg(not(target_os = "android"))]
    {
        let _ = app;
        tauri::async_runtime::spawn_blocking(move || match entry(&key)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(error.to_string()),
        }).await.map_err(|error| error.to_string())?
    }
    #[cfg(target_os = "android")]
    return crate::android::credential(&app, "deleteCredential", key, None).await.map(|_| ());
}
