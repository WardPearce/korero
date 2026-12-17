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
fn with_entry<T>(
    key: &str,
    operation: impl Fn(&keyring::Entry) -> keyring::Result<T>,
) -> CommandResult<T> {
    let entry = keyring::Entry::new("app.korero.chat", key).map_err(|error| error.to_string())?;
    let result = operation(&entry);
    #[cfg(target_os = "linux")]
    let result = if result.as_ref().is_err_and(secret_service_missing) && start_secret_service() {
        operation(&entry)
    } else {
        result
    };

    result.map_err(|error| {
        #[cfg(target_os = "linux")]
        if secret_service_missing(&error) {
            return "The desktop keyring is unavailable. Start a Secret Service provider and try again."
                .into();
        }
        error.to_string()
    })
}

#[cfg(target_os = "linux")]
fn secret_service_missing(error: &keyring::Error) -> bool {
    use std::error::Error;

    error
        .source()
        .and_then(|cause| cause.source())
        .and_then(|cause| cause.downcast_ref::<dbus::Error>())
        .is_some_and(|error| {
            matches!(
                error.name(),
                Some("org.freedesktop.DBus.Error.ServiceUnknown"
                    | "org.freedesktop.DBus.Error.NameHasNoOwner")
            )
        })
}

#[cfg(target_os = "linux")]
fn start_secret_service() -> bool {
    use std::process::{Command, Stdio};

    // Some desktop sessions install a systemd unit without a D-Bus activation file.
    Command::new("systemctl")
        .args(["--user", "start", "dbus-org.freedesktop.secrets.service"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

#[tauri::command]
pub async fn credential_read(app: AppHandle, key: String) -> CommandResult<Option<String>> {
    validate(&key)?;
    #[cfg(not(target_os = "android"))]
    {
        let _ = app;
        tauri::async_runtime::spawn_blocking(move || {
            with_entry(&key, |entry| match entry.get_password() {
                Ok(value) => Ok(Some(value)),
                Err(keyring::Error::NoEntry) => Ok(None),
                Err(error) => Err(error),
            })
        })
        .await
        .map_err(|error| error.to_string())?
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
        tauri::async_runtime::spawn_blocking(move || {
            with_entry(&key, |entry| entry.set_password(&value))
        })
        .await
        .map_err(|error| error.to_string())?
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
        tauri::async_runtime::spawn_blocking(move || {
            with_entry(&key, |entry| match entry.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(error) => Err(error),
            })
        })
        .await
        .map_err(|error| error.to_string())?
    }
    #[cfg(target_os = "android")]
    return crate::android::credential(&app, "deleteCredential", key, None).await.map(|_| ());
}
