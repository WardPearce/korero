use std::{
    ptr,
    sync::{atomic::AtomicBool, Arc},
};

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
use crate::{pipeline::element, video::FrameHandler};

#[derive(Clone)]
pub(super) enum SourceId {
    Monitor(u64),
    Window(u64),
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
    if pid == std::process::id() || unsafe { IsWindowVisible(handle) } == 0 {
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
                id: SourceId::Window(handle as u64),
            });
        }
    }
    1
}

pub(super) async fn video(id: &SourceId, _: FrameHandler, _: Arc<AtomicBool>) -> Result<Input> {
    let source = element("d3d11screencapturesrc")?;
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
        SourceId::Window(handle) => {
            ensure!(unsafe { IsWindow(handle as HWND) } != 0, "The selected window is gone");
            source.set_property_from_str("capture-api", "wgc");
            source.set_property("window-handle", handle);
            source.set_property("show-border", true);
        }
    }
    source.set_property("show-cursor", true);
    Ok(Input {
        element: source,
        fixed_rate: true,
    })
}

pub(crate) async fn audio(_: &SourceId) -> Result<Input> {
    let source = element("wasapi2src")?;
    source.set_property_from_str("loopback-mode", "exclude-process-tree");
    source.set_property("loopback-target-pid", std::process::id());
    source.set_property("low-latency", true);
    Ok(Input {
        element: source,
        fixed_rate: false,
    })
}
