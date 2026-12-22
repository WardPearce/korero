use std::ptr;

use anyhow::{ensure, Result};
use gst::prelude::*;
use windows_sys::core::BOOL;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, RECT},
    Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO},
    UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsWindow, IsWindowVisible,
    },
};

use super::{Source, SourceKind};
use crate::pipeline::element;

#[derive(Clone)]
pub(super) enum SourceId {
    Monitor(u64),
    Window { handle: u64, pid: u32 },
}

pub(crate) struct Input {
    pub element: gst::Element,
    pub fixed_rate: bool,
}

pub(super) async fn list() -> Result<Vec<Source>> {
    tokio::task::spawn_blocking(|| {
        let mut sources = Vec::new();
        // The Win32 enumeration callbacks are synchronous. The vector lives through both calls.
        unsafe {
            let data = ptr::from_mut(&mut sources) as LPARAM;
            EnumDisplayMonitors(ptr::null_mut(), ptr::null(), Some(monitor), data);
            EnumWindows(Some(window), data);
        }
        Ok(sources)
    })
    .await?
}

unsafe extern "system" fn monitor(handle: HMONITOR, _: HDC, rect: *mut RECT, data: LPARAM) -> BOOL {
    let sources = unsafe { &mut *(data as *mut Vec<Source>) };
    let rect = unsafe { &*rect };
    let number = sources.len() + 1;
    let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
    sources.push(Source {
        label: format!("Display {number} ({width} × {height})"),
        kind: SourceKind::Display,
        id: SourceId::Monitor(handle as u64),
    });
    1
}

unsafe extern "system" fn window(handle: HWND, data: LPARAM) -> BOOL {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(handle, &mut pid) };
    if pid == 0 || pid == std::process::id() || unsafe { IsWindowVisible(handle) } == 0 {
        return 1;
    }
    let length = unsafe { GetWindowTextLengthW(handle) };
    if length > 0 {
        let mut title = vec![0_u16; (length + 1) as usize];
        let copied = unsafe { GetWindowTextW(handle, title.as_mut_ptr(), length + 1) };
        if copied > 0 {
            let sources = unsafe { &mut *(data as *mut Vec<Source>) };
            sources.push(Source {
                label: String::from_utf16_lossy(&title[..copied as usize]),
                kind: SourceKind::Window,
                id: SourceId::Window {
                    handle: handle as u64,
                    pid,
                },
            });
        }
    }
    1
}

pub(super) fn modern_available() -> bool {
    ["d3d12screencapturesrc", "d3d12convert", "d3d12download"]
        .into_iter()
        .all(crate::pipeline::has)
}

pub(super) async fn video(id: &SourceId, modern: bool) -> Result<Input> {
    let source = element(if modern {
        "d3d12screencapturesrc"
    } else {
        "d3d11screencapturesrc"
    })?;
    if source.find_property("tonemap").is_some() {
        source.set_property_from_str("tonemap", "reinhard");
    }
    match *id {
        SourceId::Monitor(handle) => {
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            ensure!(
                unsafe { GetMonitorInfoW(handle as HMONITOR, &mut info) } != 0,
                "The selected display is gone"
            );
            source.set_property("monitor-handle", handle);
        }
        SourceId::Window { handle, pid } => {
            validate_window(handle, pid)?;
            source.set_property_from_str("capture-api", "wgc");
            source.set_property("window-handle", handle);
            if source.find_property("show-border").is_some() {
                source.set_property("show-border", true);
            }
        }
    }
    source.set_property("show-cursor", true);
    Ok(Input {
        element: source,
        fixed_rate: true,
    })
}

pub(crate) async fn audio(id: &SourceId) -> Result<Input> {
    let source = element("wasapi2src")?;
    let (mode, pid) = match *id {
        SourceId::Monitor(_) => ("exclude-process-tree", std::process::id()),
        SourceId::Window { handle, pid } => {
            validate_window(handle, pid)?;
            ("include-process-tree", pid)
        }
    };
    source.set_property_from_str("loopback-mode", mode);
    source.set_property("loopback-target-pid", pid);
    source.set_property("loopback", true);
    source.set_property("low-latency", true);
    Ok(Input {
        element: source,
        fixed_rate: false,
    })
}

pub(super) fn available() -> (bool, bool) {
    let audio = element("wasapi2src").is_ok_and(|source| {
        source.find_property("loopback-mode").is_some() && source.find_property("loopback-target-pid").is_some()
    });
    (
        modern_available() || crate::pipeline::has("d3d11screencapturesrc"),
        audio,
    )
}

fn validate_window(handle: u64, pid: u32) -> Result<()> {
    let mut current = 0;
    unsafe { GetWindowThreadProcessId(handle as HWND, &mut current) };
    ensure!(
        current == pid && current != 0 && unsafe { IsWindow(handle as HWND) } != 0,
        "The selected window is gone"
    );
    Ok(())
}
