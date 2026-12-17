use std::{
    os::fd::{AsRawFd, OwnedFd},
    sync::{atomic::AtomicBool, Arc},
};

use anyhow::{ensure, Context, Result};
use ashpd::desktop::{
    screencast::{
        CursorMode, OpenPipeWireRemoteOptions, Screencast, SelectSourcesOptions, SourceType, StartCastOptions,
    },
    CreateSessionOptions, Session,
};
use futures::StreamExt;
use gst::prelude::*;
use x11rb::{
    connection::Connection,
    protocol::{
        randr,
        xproto::{Atom, AtomEnum, ConnectionExt, MapState},
    },
};

use super::{Source, SourceKind};
use crate::{pipeline::element, video::FrameHandler};

#[derive(Clone)]
pub(super) enum SourceId {
    Portal,
    Display {
        root: u32,
        left: u32,
        top: u32,
        width: u32,
        height: u32,
    },
    Window(u32),
}

pub(crate) struct Input {
    pub element: gst::Element,
    pub fixed_rate: bool,
    _portal: Option<Portal>,
}

struct Portal {
    session: Arc<Session<Screencast>>,
    runtime: tokio::runtime::Handle,
    fd: Option<OwnedFd>,
    closed: Option<tokio::task::JoinHandle<()>>,
}

impl Drop for Portal {
    fn drop(&mut self) {
        if let Some(closed) = self.closed.take() {
            closed.abort();
        }
        let session = self.session.clone();
        self.runtime.spawn(async move {
            let _ = session.close().await;
        });
    }
}

pub(super) fn initialize_capture() {
    use std::ffi::{c_int, c_void};

    #[repr(C)]
    struct XErrorEvent {
        kind: c_int,
        display: *mut c_void,
        resource: std::ffi::c_ulong,
        serial: std::ffi::c_ulong,
        error_code: u8,
        request_code: u8,
        minor_code: u8,
    }
    type Handler = unsafe extern "C" fn(*mut c_void, *mut XErrorEvent) -> c_int;
    #[link(name = "X11")]
    extern "C" {
        fn XInitThreads() -> c_int;
        fn XSetErrorHandler(handler: Option<Handler>) -> Option<Handler>;
    }
    // Xlib's default handler exits the process. ximagesrc gets BadMatch whenever a shared
    // window is partly off-screen or unmapped, which must not close Korero.
    unsafe extern "C" fn log_error(_: *mut c_void, event: *mut XErrorEvent) -> c_int {
        let event = unsafe { &*event };
        log::debug!(
            "Ignored X error {} for request {}.{}",
            event.error_code,
            event.request_code,
            event.minor_code
        );
        0
    }
    // Xlib must see this before the first Xlib call. ximagesrc runs on streaming threads.
    unsafe {
        XInitThreads();
        XSetErrorHandler(Some(log_error));
    }
}

pub(super) async fn list() -> Result<Vec<Source>> {
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|value| !value.is_empty())
        || std::env::var("XDG_SESSION_TYPE").as_deref() == Ok("wayland");
    if wayland {
        return Ok(vec![Source {
            label: "Selected source".into(),
            kind: SourceKind::Portal,
            id: SourceId::Portal,
        }]);
    }
    tokio::task::spawn_blocking(x11_sources).await?
}

fn x11_sources() -> Result<Vec<Source>> {
    let (conn, _) = x11rb::connect(None).context("Connecting to the X11 display")?;
    let mut sources = Vec::new();
    let atom = |name: &[u8]| -> Result<Atom> { Ok(conn.intern_atom(false, name)?.reply()?.atom) };
    let clients = atom(b"_NET_CLIENT_LIST_STACKING")?;
    let name = atom(b"_NET_WM_NAME")?;
    let pid = atom(b"_NET_WM_PID")?;
    let mut display_number = 0;
    for screen in &conn.setup().roots {
        let monitors = randr::get_monitors(&conn, screen.root, true)
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .map(|reply| reply.monitors)
            .unwrap_or_default();
        let areas: Vec<_> = if monitors.is_empty() {
            vec![(0, 0, screen.width_in_pixels.into(), screen.height_in_pixels.into())]
        } else {
            monitors
                .into_iter()
                .filter_map(|monitor| {
                    Some((
                        u32::try_from(monitor.x).ok()?,
                        u32::try_from(monitor.y).ok()?,
                        u32::from(monitor.width),
                        u32::from(monitor.height),
                    ))
                })
                .collect()
        };
        for (left, top, width, height) in areas {
            if width == 0 || height == 0 {
                continue;
            }
            display_number += 1;
            sources.push(Source {
                label: format!("Display {display_number} ({width} × {height})"),
                kind: SourceKind::Display,
                id: SourceId::Display {
                    root: screen.root,
                    left,
                    top,
                    width,
                    height,
                },
            });
        }
        let windows: Vec<u32> = conn
            .get_property(false, screen.root, clients, AtomEnum::WINDOW, 0, 2048)
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .and_then(|reply| reply.value32().map(Iterator::collect))
            .filter(|windows: &Vec<_>| !windows.is_empty())
            .unwrap_or_else(|| {
                conn.query_tree(screen.root)
                    .ok()
                    .and_then(|cookie| cookie.reply().ok())
                    .map(|tree| tree.children)
                    .unwrap_or_default()
            });
        for window in windows.into_iter().rev() {
            let attributes = conn.get_window_attributes(window)?.reply();
            if !attributes.is_ok_and(|attributes| attributes.map_state == MapState::VIEWABLE) {
                continue;
            }
            let owner = conn
                .get_property(false, window, pid, AtomEnum::CARDINAL, 0, 1)?
                .reply()
                .ok()
                .and_then(|reply| reply.value32()?.next());
            if owner == Some(std::process::id()) {
                continue;
            }
            let title = [name, AtomEnum::WM_NAME.into()].into_iter().find_map(|property| {
                let reply = conn
                    .get_property(false, window, property, AtomEnum::ANY, 0, 256)
                    .ok()?
                    .reply()
                    .ok()?;
                let name = String::from_utf8_lossy(&reply.value).trim().to_owned();
                (!name.is_empty()).then_some(name)
            });
            if let Some(label) = title {
                sources.push(Source {
                    label,
                    kind: SourceKind::Window,
                    id: SourceId::Window(window),
                });
            }
        }
    }
    sources.sort_by_key(|source| source.kind == SourceKind::Window);
    Ok(sources)
}

pub(super) async fn video(id: &SourceId, _: FrameHandler, _: Arc<AtomicBool>) -> Result<Input> {
    if matches!(id, SourceId::Portal) {
        let source = element("pipewiresrc")?;
        let portal = Screencast::new()
            .await
            .context("Opening the desktop screen-sharing portal")?;
        let (portal, mut lease) = tokio::spawn(async move {
            let session = portal.create_session(CreateSessionOptions::default()).await?;
            Ok::<_, ashpd::Error>((
                portal,
                Portal {
                    session: Arc::new(session),
                    runtime: tokio::runtime::Handle::current(),
                    fd: None,
                    closed: None,
                },
            ))
        })
        .await??;
        let types = portal.available_source_types().await? & (SourceType::Monitor | SourceType::Window);
        ensure!(
            !types.is_empty(),
            "The desktop portal offers no display or window capture"
        );
        let cursor = portal.available_cursor_modes().await.unwrap_or_default();
        let mut options = SelectSourcesOptions::default().set_sources(types).set_multiple(false);
        if cursor.contains(CursorMode::Embedded) {
            options = options.set_cursor_mode(CursorMode::Embedded);
        }
        portal.select_sources(&lease.session, options).await?.response()?;
        let streams = portal
            .start(&lease.session, None, StartCastOptions::default())
            .await?
            .response()?;
        let stream = streams.streams().first().context("No source was selected")?;
        let fd = portal
            .open_pipe_wire_remote(&lease.session, OpenPipeWireRemoteOptions::default())
            .await?;
        // pipewiresrc borrows this descriptor and duplicates it when opening the remote.
        source.set_property("fd", fd.as_raw_fd());
        source.set_property("path", stream.pipe_wire_node_id().to_string());
        source.set_property("keepalive-time", 500_i32);
        lease.fd = Some(fd);
        let session = lease.session.clone();
        let watched = source.downgrade();
        lease.closed = Some(tokio::spawn(async move {
            if let Ok(mut closed) = session.receive_closed().await {
                if closed.next().await.is_some() {
                    if let Some(source) = watched.upgrade() {
                        gst::element_error!(
                            source,
                            gst::ResourceError::Read,
                            ("The desktop portal ended screen capture")
                        );
                    }
                }
            }
        }));
        return Ok(Input {
            element: square_pixels(source)?,
            fixed_rate: false,
            _portal: Some(lease),
        });
    }
    let source = element("ximagesrc")?;
    source.set_property("show-pointer", true);
    match *id {
        SourceId::Display {
            root,
            left,
            top,
            width,
            height,
        } => {
            source.set_property("xid", u64::from(root));
            source.set_property("startx", left);
            source.set_property("starty", top);
            source.set_property("endx", left + width - 1);
            source.set_property("endy", top + height - 1);
        }
        SourceId::Window(id) => source.set_property("xid", u64::from(id)),
        SourceId::Portal => unreachable!(),
    }
    Ok(Input {
        element: source,
        fixed_rate: true,
        _portal: None,
    })
}

/// Some portals (COSMIC) omit the pixel aspect ratio. pipewiresrc then fixates it to the
/// extreme 1/2147483647 from downstream's range, and scaling the preview overflows.
fn square_pixels(source: gst::Element) -> Result<gst::Element> {
    let bin = gst::Bin::new();
    let filter = crate::pipeline::filter(
        &gst::Caps::builder("video/x-raw")
            .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
            .build(),
    )?;
    crate::pipeline::chain(&bin, &[&source, &filter])?;
    let output = filter.static_pad("src").context("Missing capture output")?;
    bin.add_pad(&gst::GhostPad::with_target(&output)?)?;
    Ok(bin.upcast())
}

pub(crate) async fn audio(_: &SourceId) -> Result<Input> {
    let source = element("pulsesrc")?;
    source.set_property("device", "@DEFAULT_MONITOR@");
    source.set_property("provide-clock", false);
    Ok(Input {
        element: source,
        fixed_rate: false,
        _portal: None,
    })
}
