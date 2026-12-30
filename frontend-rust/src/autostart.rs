//! Starting Korero.chat when you sign in (`frontend/electron/autostart.mjs`).
//!
//! The operating system's own entry is the only record, so the General page always shows what
//! will actually happen at the next sign-in:
//!
//! - Linux: an XDG autostart entry in `$XDG_CONFIG_HOME/autostart`.
//! - Windows: a value under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
//! - macOS: a LaunchAgent in `~/Library/LaunchAgents` with `RunAtLoad`.

use crate::i18n::t_with;
use std::path::PathBuf;

/// The app ID the Linux package and the LaunchAgent use, distinct from the Electron app's.
#[cfg_attr(windows, allow(dead_code))]
const APP_ID: &str = "chat.korero.gpui";

/// Whether autostart can be changed on this platform.
pub fn supported() -> bool {
    cfg!(any(target_os = "linux", target_os = "macos", windows))
}

/// The executable autostart should launch. An AppImage runs from a temporary mount, so it
/// points at the image itself.
fn executable() -> Result<PathBuf, String> {
    if let Some(image) = std::env::var_os("APPIMAGE").filter(|image| !image.is_empty()) {
        return Ok(PathBuf::from(image));
    }
    std::env::current_exe().map_err(|error| t_with("native.autostart.couldntFindKoreroChatProgram", &[("error", &error)]))
}

#[cfg(target_os = "linux")]
mod platform {
    use std::path::PathBuf;

    use super::{executable, APP_ID};
    use crate::i18n::{t, t_with};

    fn entry_path() -> Option<PathBuf> {
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|dir| !dir.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
        Some(config.join("autostart").join(format!("{APP_ID}.desktop")))
    }

    /// Quotes a path for a Desktop Entry `Exec=` value, escaping its reserved characters.
    pub(super) fn quote_exec(value: &str) -> String {
        let mut quoted = String::with_capacity(value.len() + 2);
        quoted.push('"');
        for c in value.chars() {
            if matches!(c, '"' | '`' | '$' | '\\') {
                quoted.push('\\');
            }
            quoted.push(c);
        }
        quoted.push('"');
        quoted
    }

    pub fn enabled() -> bool {
        entry_path().is_some_and(|path| path.is_file())
    }

    pub fn set(enabled: bool) -> Result<(), String> {
        let path = entry_path().ok_or(t("native.autostart.couldntFindYourConfigurationFolder"))?;
        if !enabled {
            return match std::fs::remove_file(&path) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(t_with("native.autostart.couldntRemoveAutostartEntry", &[("error", &error)])),
                _ => Ok(()),
            };
        }
        let exe = executable()?;
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName=Korero.chat (native)\nExec={}\nIcon={APP_ID}\nTerminal=false\nX-GNOME-Autostart-enabled=true\n",
            quote_exec(&exe.to_string_lossy())
        );
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|error| t_with("native.autostart.couldntCreate", &[("dir", &dir.display()), ("error", &error)]))?;
        }
        std::fs::write(&path, entry).map_err(|error| t_with("native.autostart.couldntWriteAutostartEntry", &[("error", &error)]))
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use std::path::PathBuf;

    use super::{executable, APP_ID};
    use crate::i18n::{t, t_with};

    fn agent_path() -> Option<PathBuf> {
        let home = std::env::var_os("HOME")?;
        Some(PathBuf::from(home).join("Library/LaunchAgents").join(format!("{APP_ID}.plist")))
    }

    fn escape_xml(value: &str) -> String {
        value.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
    }

    pub fn enabled() -> bool {
        agent_path().is_some_and(|path| path.is_file())
    }

    pub fn set(enabled: bool) -> Result<(), String> {
        let path = agent_path().ok_or(t("native.autostart.couldntFindYourHomeFolder"))?;
        if !enabled {
            return match std::fs::remove_file(&path) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(t_with("native.autostart.couldntRemoveLoginItem", &[("error", &error)])),
                _ => Ok(()),
            };
        }
        let exe = executable()?;
        let plist = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
             <plist version=\"1.0\">\n<dict>\n\
             \t<key>Label</key>\n\t<string>{APP_ID}</string>\n\
             \t<key>ProgramArguments</key>\n\t<array>\n\t\t<string>{}</string>\n\t</array>\n\
             \t<key>RunAtLoad</key>\n\t<true/>\n\
             \t<key>ProcessType</key>\n\t<string>Interactive</string>\n\
             </dict>\n</plist>\n",
            escape_xml(&exe.to_string_lossy())
        );
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|error| t_with("native.autostart.couldntCreate", &[("dir", &dir.display()), ("error", &error)]))?;
        }
        std::fs::write(&path, plist).map_err(|error| t_with("native.autostart.couldntWriteLoginItem", &[("error", &error)]))
    }
}

#[cfg(windows)]
mod platform {
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;

    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ};

    use super::executable;
    use crate::i18n::{t, t_with};

    const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const VALUE: &str = "Korero.chat (native)";

    fn wide(value: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
        value.as_ref().encode_wide().chain(std::iter::once(0)).collect()
    }

    pub fn enabled() -> bool {
        let (key, value) = (wide(RUN_KEY), wide(VALUE));
        // SAFETY: both names are NUL-terminated; a null buffer only asks whether the value exists.
        unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr(), RRF_RT_REG_SZ, ptr::null_mut(), ptr::null_mut(), ptr::null_mut()) == ERROR_SUCCESS }
    }

    pub fn set(enabled: bool) -> Result<(), String> {
        let (key, value) = (wide(RUN_KEY), wide(VALUE));
        let status = if enabled {
            let command = wide(format!("\"{}\"", executable()?.display()));
            let bytes = u32::try_from(command.len() * 2).map_err(|_| t("native.autostart.programPathIsTooLong"))?;
            // SAFETY: the names are NUL-terminated and `command` holds `bytes` bytes of REG_SZ data.
            unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr(), REG_SZ, command.as_ptr().cast(), bytes) }
        } else {
            // SAFETY: both names are NUL-terminated.
            match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr()) } {
                ERROR_FILE_NOT_FOUND => ERROR_SUCCESS,
                status => status,
            }
        };
        if status == ERROR_SUCCESS { Ok(()) } else { Err(t_with("native.autostart.windowsCouldntChangeStartupEntry", &[("status", &status)])) }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod platform {
    use crate::i18n::t;

    pub fn enabled() -> bool {
        false
    }

    pub fn set(_enabled: bool) -> Result<(), String> {
        Err(t("native.autostart.startingOnSignInIsnt").into())
    }
}

/// Whether Korero.chat starts when you sign in.
pub fn enabled() -> bool {
    platform::enabled()
}

/// Adds or removes the sign-in entry.
pub fn set(enabled: bool) -> Result<(), String> {
    platform::set(enabled)
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::platform::quote_exec;

    #[test]
    fn quotes_exec_paths() {
        assert_eq!(quote_exec("/opt/Korero Chat/korero-gpui"), "\"/opt/Korero Chat/korero-gpui\"");
        assert_eq!(quote_exec("/tmp/a\"b$c`d\\e"), "\"/tmp/a\\\"b\\$c\\`d\\\\e\"");
    }
}
