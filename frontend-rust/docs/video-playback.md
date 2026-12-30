# Video playback in the GPUI client

Use GStreamer with a `playbin` pipeline and a clock-synchronized BGRA `AppSink`. GStreamer
handles demuxing, decoding, audio output, and playback timing. GPUI displays the frames and
owns the viewer controls. This gives the client one playback integration for Linux on X11 and
Wayland, macOS, and Windows. The playback feature is independent of screen sharing and the
libwebrtc and libmediasoupclient voice bridge. [GStreamer playback](https://gstreamer.freedesktop.org/documentation/playback/playbin.html),
[GPUI platform selection](https://docs.rs/gpui_platform/latest/gpui_platform/fn.current_platform.html),
[Native media architecture](native-client.md#architecture).

## Rendering and controls

The app pins `gpui` and `gpui_platform` to 0.3.0. In that release `surface()` and
`Window::paint_surface()` take a CoreVideo pixel buffer and are gated to macOS and iOS.
`canvas()` provides a paint callback. Both `Window::paint_image()` and `img()` can draw
an `Arc<RenderImage>` backed by BGRA bytes through the shared image atlas. `img()` also
fits the frame to the viewer bounds. [Cargo manifest](../Cargo.toml),
[GPUI 0.3.0 surface source](https://github.com/zed-industries/gpui/blob/531fd5df2f7fb9c6f8406f885c5254dfa5755ba9/crates/gpui/src/elements/surface.rs),
[Canvas API](https://docs.rs/gpui/latest/gpui/fn.canvas.html),
[Image paint API](https://docs.rs/gpui/latest/gpui/struct.Window.html#method.paint_image),
[RenderImage API](https://docs.rs/gpui/latest/gpui/struct.RenderImage.html),
[ImageSource API](https://docs.rs/gpui/latest/gpui/enum.ImageSource.html).

- Fetch the attachment on Play through the existing authenticated client. The endpoint sends
  base64 JSON keyed by message ID and attachment index. Write the decoded bytes to a private
  temporary file and give GStreamer its file URI. Keep the file alive until the pipeline stops.
  The Svelte attachment gallery likewise opens one video in a viewer on demand.
  [Attachment protocol](../../docs/protocol.md#http),
  [Attachment gallery](../../frontend/src/lib/components/chat/embeds/AttachmentGallery.svelte).
- Set the pipeline’s `video-sink` to `AppSink` with `video/x-raw,format=BGRA` caps and `sync=true`.
  Copy mapped rows using their actual stride on the media worker. Keep the newest frame and
  retire replaced atlas entries with `drop_image`. Bound each frame to 1280 × 720 pixels and keep
  its aspect ratio. At 1080p30 a single BGRA copy moves about 237 MiB/s. `max-buffers=1` and
  `drop=true` can run on older GStreamer releases. `leaky-type` starts in GStreamer 1.28.
  [AppSink](https://gstreamer.freedesktop.org/documentation/app/appsink.html),
  [Video frame mapping](https://gstreamer.freedesktop.org/documentation/video/video-frame.html),
  [Sink timing](https://gstreamer.freedesktop.org/documentation/base/gstbasesink.html),
  [GPUI atlas cleanup](https://docs.rs/gpui/latest/gpui/struct.Window.html#method.drop_image).
- Drive play and pause with pipeline states, time and seek with pipeline queries and commands,
  and volume and mute with the pipeline’s audio properties. Process end-of-stream and errors
  from the bus. Show a playback error and the attachment’s download action if the runtime
  lacks a decoder. [Playback properties and bus](https://gstreamer.freedesktop.org/documentation/playback/playbin.html),
  [Time and seeking](https://gstreamer.freedesktop.org/documentation/tutorials/basic/time-management.html).

## Deployment and verification

Playback uses the `gst`, `gst-app`, and `gst-video` aliases for the same 0.25 bindings used by
`korero-screen`. The bindings use Rust 1.92 or later and GStreamer 1.14 or later with their base
APIs. Enabling screen sharing alongside playback shares those dependencies and raises the
build’s GStreamer floor to 1.22 through `v1_22`. [App manifest](../Cargo.toml),
[Screen sharing manifest](../crates/korero-screen/Cargo.toml),
[Rust crate manifest](https://docs.rs/crate/gstreamer/latest/source/Cargo.toml),
[Native API version floor](https://docs.rs/crate/gstreamer-sys/latest/source/Cargo.toml.orig).

A build needs the development SDK, and the runtime needs matching libraries and playback,
audio, demux, and decoder plugins. On Fedora, the base and good plugins supply playback and
WebM support, and `gstreamer1-plugin-libav` supplies H.264 and AAC. GStreamer also publishes SDKs
for macOS and Windows. Release packages can depend on an installed runtime or bundle the
libraries and plugins. The Rust bindings are MIT or Apache-2.0 and GStreamer is LGPL. Bundled
codec dependencies have their own licensing terms alongside the app’s AGPL-3.0-only license.
[GStreamer licensing](https://gstreamer.freedesktop.org/documentation/frequently-asked-questions/licensing.html),
[Linux installation](https://gstreamer.freedesktop.org/documentation/installing/on-linux.html),
[Fedora libav package](https://packages.fedoraproject.org/pkgs/gstreamer1-plugin-libav/gstreamer1-plugin-libav/),
[Official SDKs](https://gstreamer.freedesktop.org/download/),
[Deploying GStreamer](https://gstreamer.freedesktop.org/documentation/deploying/index.html).

A headless Fedora probe on GStreamer 1.28.9 exercised `playbin` and `playbin3` with generated
MP4/H.264+AAC and WebM/VP9+Opus clips. Each pipeline preloaded a BGRA frame, sought to 0.50 s,
then delivered 36 BGRA frames and decoded audio buffers to timed sinks before reaching EOS
1.50 s later. With the same output size limits as the app, standard, portrait, and ultrawide
fixtures fitted to 1280 × 720, 405 × 720, and 1280 × 320 respectively. The audio sink discarded
audio for this test.

A separate X11 smoke test used a real backend and the GPUI viewer to open an H.264/AAC attachment,
pause on a video frame, seek while paused, and toggle mute. Speaker output and packaged playback
on macOS and Windows still require verification.

## Alternatives

| Option | Fit for the native viewer |
| --- | --- |
| `gpui-video-player`, `alhazen-gpui`, and `gpui_video` | The published `gpui-video-player` 0.1.3 uses GStreamer but targets GPUI 0.2 or `gpui-pre` 0.3.9. `alhazen-gpui` 0.7.3 targets GPUI 0.2.2. `gpui_video` uses the bite-gpui renderer fork. [GStreamer wrapper manifest](https://raw.githubusercontent.com/cijiugechu/gpui-video-player/main/Cargo.toml), [Alhazen manifest](https://raw.githubusercontent.com/alhazen-rs/alhazen-gpui/master/Cargo.toml), [bite-gpui manifest](https://github.com/bite-gpui/gpui_video/blob/main/Cargo.toml#L441). |
| libmpv | Supplies player commands, an audio clock, and wide format support. Its portable software renderer is documented as slow, and hardware rendering requires sharing a compatible graphics context with the UI. Builds use GPL-2.0-or-later by default, with an LGPL-2.1-or-later build option. [Client API](https://github.com/mpv-player/mpv/blob/master/include/mpv/client.h), [Render API](https://github.com/mpv-player/mpv/blob/master/include/mpv/render.h), [Licensing](https://github.com/mpv-player/mpv/blob/master/Copyright). |
| Wry with HTML video | Browser video includes audio and controls. Wry uses WebView2 on Windows, WebKit on macOS, and GTK with WebKitGTK on Linux. Raw child-window embedding supports X11 on Linux, and the Wayland route requires a GTK container. Wry is MIT or Apache-2.0. [Embedding API](https://github.com/tauri-apps/wry/blob/dev/src/lib.rs), [Wry platforms](https://github.com/tauri-apps/wry#platform-considerations), [Wry manifest](https://raw.githubusercontent.com/tauri-apps/wry/wry-v0.57.3/Cargo.toml). |
| FFmpeg | `libavformat` and `libavcodec` provide demuxing and decoding. The app would implement frame scheduling, audio output and synchronization, seeking, and controls. `ffplay` supplies a separate SDL player window. Linked FFmpeg builds are LGPL-2.1-or-later by default, with optional GPL components. [Demux API](https://ffmpeg.org/doxygen/trunk/group__libavf.html), [Decode API](https://ffmpeg.org/doxygen/trunk/group__lavc__encdec.html), [ffplay](https://ffmpeg.org/ffplay.html), [Licensing](https://ffmpeg.org/legal.html). |
