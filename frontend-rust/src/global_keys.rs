//! System-wide key state, so shortcuts work while other apps are focused, like the Electron
//! client (`electron/shortcuts.mjs`). It only listens: every key still reaches the focused app.
//!
//! - X11 (including XWayland sessions with `DISPLAY` set): raw XInput 2 key and button events on
//!   the root window, which X11 delivers whichever window has focus. Under Wayland this sees only
//!   keys sent to X11 windows, as in Electron.
//! - Windows: polls `GetAsyncKeyState` for the watched keys every 15 ms.
//! - Elsewhere: unsupported; shortcuts work while Korero.chat is focused.
//!
//! The listener runs on its own thread and reports the full set of held DOM codes on every change.

use crate::i18n::{t, t_with};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use futures::channel::mpsc::UnboundedSender;

/// A running listener. Dropping it stops the thread.
pub struct GlobalKeys {
    stop: Arc<AtomicBool>,
}

impl Drop for GlobalKeys {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Whether this platform can listen system-wide.
pub fn supported() -> bool {
    cfg!(windows) || (cfg!(target_os = "linux") && std::env::var_os("DISPLAY").is_some_and(|display| !display.is_empty()))
}

/// Starts listening. `changes` receives the held keys after every change, and an empty set if the
/// listener stops (the X server went away). Fails if the platform or server can't do it.
pub fn start(changes: UnboundedSender<HashSet<String>>) -> Result<GlobalKeys, String> {
    if !supported() {
        return Err(t("native.globalKeys.systemWideShortcutsArentSupported").into());
    }
    let stop = Arc::new(AtomicBool::new(false));
    platform::spawn(changes, stop.clone())?;
    Ok(GlobalKeys { stop })
}

#[cfg(target_os = "linux")]
mod platform {
    use super::*;
    use crate::state::shortcuts::{key_table, BUTTONS};
    use std::collections::HashMap;
    use x11rb::connection::Connection;
    use x11rb::protocol::xinput::{self, ConnectionExt as _, EventMask, XIEventMask};
    use x11rb::protocol::xproto::ConnectionExt as _;
    use x11rb::protocol::Event;

    pub fn spawn(changes: UnboundedSender<HashSet<String>>, stop: Arc<AtomicBool>) -> Result<(), String> {
        let (connection, screen) = x11rb::connect(None).map_err(|error| t_with("native.globalKeys.couldntConnectToXServer", &[("error", &error)]))?;
        let version = connection
            .xinput_xi_query_version(2, 0)
            .map_err(|error| error.to_string())?
            .reply()
            .map_err(|_| t("native.globalKeys.xServerDoesNotSupport").to_string())?;
        if version.major_version < 2 {
            return Err(t("native.globalKeys.xServerDoesNotSupport").into());
        }
        let root = connection.setup().roots[screen].root;
        let mask = XIEventMask::RAW_KEY_PRESS | XIEventMask::RAW_KEY_RELEASE | XIEventMask::RAW_BUTTON_PRESS | XIEventMask::RAW_BUTTON_RELEASE;
        connection
            .xinput_xi_select_events(root, &[EventMask { deviceid: xinput::Device::ALL_MASTER.into(), mask: vec![mask] }])
            .map_err(|error| error.to_string())?
            .check()
            .map_err(|error| t_with("native.globalKeys.couldntListenForKeys", &[("error", &format!("{:?}", error))]))?;
        connection.flush().map_err(|error| error.to_string())?;
        // Make sure the window is usable before reporting success.
        connection.get_input_focus().map_err(|error| error.to_string())?.reply().map_err(|error| error.to_string())?;

        let by_keycode: HashMap<u32, String> = key_table().iter().map(|(code, evdev, _)| (evdev + 8, code.clone())).collect();
        let by_button: HashMap<u32, String> = BUTTONS.iter().map(|(code, button, _)| (*button as u32, code.to_string())).collect();
        std::thread::Builder::new()
            .name("korero-global-keys".into())
            .spawn(move || {
                let mut down: HashSet<String> = HashSet::new();
                while !stop.load(Ordering::Relaxed) {
                    let event = match connection.poll_for_event() {
                        Ok(Some(event)) => event,
                        Ok(None) => {
                            std::thread::sleep(std::time::Duration::from_millis(5));
                            continue;
                        }
                        Err(_) => break,
                    };
                    let (code, press) = match event {
                        Event::XinputRawKeyPress(event) => (by_keycode.get(&event.detail), true),
                        Event::XinputRawKeyRelease(event) => (by_keycode.get(&event.detail), false),
                        Event::XinputRawButtonPress(event) => (by_button.get(&event.detail), true),
                        Event::XinputRawButtonRelease(event) => (by_button.get(&event.detail), false),
                        _ => continue,
                    };
                    let Some(code) = code else { continue };
                    let changed = if press { down.insert(code.clone()) } else { down.remove(code) };
                    if changed && changes.unbounded_send(down.clone()).is_err() {
                        return;
                    }
                }
                // Lost the server, or asked to stop: nothing is held any more.
                let _ = changes.unbounded_send(HashSet::new());
            })
            .map_err(|error| error.to_string())?;
        Ok(())
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use crate::state::shortcuts::{key_table, BUTTONS};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, MapVirtualKeyW, MAPVK_VSC_TO_VK};

    pub fn spawn(changes: UnboundedSender<HashSet<String>>, stop: Arc<AtomicBool>) -> Result<(), String> {
        std::thread::Builder::new()
            .name("korero-global-keys".into())
            .spawn(move || {
                let mut watched: Vec<(String, i32)> = Vec::new();
                for (code, scan, virtual_key) in key_table() {
                    let virtual_key = match virtual_key {
                        Some(key) => *key,
                        // Letters and punctuation move with the layout: resolve the scan code.
                        None => unsafe { MapVirtualKeyW(*scan, MAPVK_VSC_TO_VK) },
                    };
                    if virtual_key != 0 {
                        watched.push((code.clone(), virtual_key as i32));
                    }
                }
                watched.extend(BUTTONS.iter().map(|(code, _, key)| (code.to_string(), *key as i32)));
                let mut last: HashSet<String> = HashSet::new();
                while !stop.load(Ordering::Relaxed) {
                    let down: HashSet<String> =
                        watched.iter().filter(|(_, key)| unsafe { GetAsyncKeyState(*key) } as u16 & 0x8000 != 0).map(|(code, _)| code.clone()).collect();
                    if down != last {
                        last = down.clone();
                        if changes.unbounded_send(down).is_err() {
                            return;
                        }
                    }
                    std::thread::sleep(std::time::Duration::from_millis(15));
                }
            })
            .map_err(|error| error.to_string())?;
        Ok(())
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
mod platform {
    use super::*;

    pub fn spawn(_: UnboundedSender<HashSet<String>>, _: Arc<AtomicBool>) -> Result<(), String> {
        Err(t("native.globalKeys.systemWideShortcutsArentSupported").into())
    }
}
