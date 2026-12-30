# Korero.chat native client (GPUI)

The Korero.chat desktop client in Rust with [GPUI](https://crates.io/crates/gpui) 0.3.0, Zed's
GPU-accelerated UI framework. Its layout, design tokens and copy follow the SvelteKit app in
`../frontend`. Networking is in [`crates/korero-client`](crates/korero-client), which doesn't
depend on GPUI. Voice uses [`crates/korero-media`](crates/korero-media) (libwebrtc and
libmediasoupclient through a C++ bridge) and [`crates/korero-voice`](crates/korero-voice), which
runs a call from session events. See [`docs/native-client.md`](docs/native-client.md) for the design and status.

## Live and demo mode

`cargo run` starts the **live** client. It talks to real Korero.chat servers:

- local identities and hosted accounts, including encrypted identity backups and device links;
- connecting by address or invitation link, with certificate pinning and approval;
- owner setup, login and registration (server password, invitation code);
- saved servers and device sessions that resume on relaunch;
- the channel tree, members, roles, presence and online counts from the server;
- channel chat with live messages, older history, replies, edits, deletion, reactions, pins,
  search and typing indicators;
- direct messages: end-to-end encrypted conversations with contacts, delivered through any
  server you share, with safety-code verification, blocking and pokes;
- chat files via the picker, drag and drop or clipboard, with inline PNG, JPEG, WebP and GIF
  previews, a larger image viewer, audio and video playback, and downloads;
- voice: joining and leaving channels (including password-protected ones), sending and hearing
  audio, mute, deafen and AFK, speaking indicators, and recovery after the connection drops;
- screen sharing with a local preview, selectable quality and system audio, plus an in-channel
  viewer that can watch multiple shares at once;
- Audio settings: microphone and playback devices, input and output levels, a microphone
  preview with a level meter, the input modes (automatic voice activation, open microphone,
  voice activity with a threshold, push-to-talk and toggle-to-talk), the noise gate, and the
  echo cancellation, noise suppression and automatic gain toggles. Changes apply to the running
  call;
- system-wide talk, mute, deafen, and AFK shortcuts on Windows and X11, configured on the
  Shortcuts page. Other platforms use focused-window shortcuts.
- per-person volume (right-click a member in your voice channel), saved per server;
- Notifications settings with spoken or tone presets, per-event sounds, a volume control, custom
  phrases and cues, MP3 files, and background system alerts for pokes, mentions and direct messages;
- Account settings: hosted account conversion, provider transfer, recovery codes, server display name and signed-in sessions;
- Channel creation, editing, deletion and per-role permissions.
- Server preferences, banners, users and roles, metrics, the audit log, invitations, and custom
  emojis and stickers.
- select all, copy and cut in text fields;
- automatic reconnection that restores your channel and presence.

**Not implemented yet in live mode:** direct messages, leave and whisper shortcuts,
game audio and the other settings pages' effects. These show a notice or keep their static UI.

`cargo run -- --demo` shows every screen with the sample data in `src/data.rs` and no server connection.
Open a page or dialog directly with `--view` (implies demo mode):

```sh
cargo run -- --view admin-roles
```

Views: `chat`, `dm`, `server-settings`, `admin-users`, `admin-roles`, `admin-metrics`,
`admin-audit`, `admin-invitations`, `admin-emojis`, `channel-settings`, `general`, `appearance`,
`chat-settings`, `audio`, `shortcuts`, `account`, `identity`, `notifications`, `speech`, `update`,
`sign-in`, `connect`, `create-channel`, `join-password`, `delete-channel`, `afk`, `safety-code`.

`KORERO_GPUI_PROFILE=<name>` keeps a separate profile (saved servers, identity and sessions), so
two clients can run side by side. If no OS credential store is reachable, secrets go to an
owner-only `secrets.json` in the profile directory.

`KORERO_GPUI_AUDIO=synthetic` replaces the microphone with a 440 Hz test tone and plays nothing,
for testing voice without audio hardware. The tone is steady, so noise suppression removes most
of it. Turn noise suppression off to see the speaking indicator on other clients.

### Hosted accounts

At sign-in, use `account.korero.chat` or enter another HTTPS account provider. A hosted
account syncs your identity, server bookmarks, saved server passwords and appearance with
the Svelte client. Both clients encrypt the same profile format with keys derived on the
device. See [Authentication](../docs/authentication.md) for provider configuration and recovery.

In **Settings → Account**, choose **Convert to a hosted account** or **Transfer to another
provider** to carry the existing identity, bookmarks and appearance to the destination.
**Export identity** saves an encrypted `korero.identity` file that either client can import.
**Show link code** displays a QR code for another device. On the native client, **Link from
another device** accepts a QR image or copied device link and the separate link code.

### Notification audio and speech

The first build downloads the matching Sherpa-ONNX shared libraries. Set `SHERPA_ONNX_LIB_DIR`
to use an existing installation, or `SHERPA_ONNX_ARCHIVE_DIR` to use a downloaded release archive.
Notification audio also works in builds without the `voice` feature.

Spoken events can play the frontend’s recorded phrases immediately. Enabling text-to-speech in
Speech settings downloads the 126 MiB Kokoro model into `speech-models` in the Korero configuration
directory. Sherpa-ONNX then generates announcements on-device using the chosen voice and speed.
Built-in tones and custom cue JSON are rendered by a port of the web client's Tone.js voices (bell, pluck,
pad and knock) and its lowpass, reverb and limiter chain, so both clients sound alike.
Builds without screen sharing can still preview the viewer cues in Settings.

### Chat attachment playback

The default `video` Cargo feature uses GStreamer. File playback begins when you open an audio
or video attachment. Korero downloads the file through the signed-in server connection, then
plays it in its own viewer. Available formats depend on installed GStreamer plug-ins.

On Fedora, install the development libraries and plug-ins for formats such as MP4 and WebM:

```sh
sudo dnf install gstreamer1-devel gstreamer1-plugins-base-devel \\
  gstreamer1-plugins-base gstreamer1-plugins-good gstreamer1-plugin-libav
```

`cargo run --no-default-features --features video` enables chat playback without voice or screen sharing.
`cargo run --no-default-features` still supports chat, file downloads and image previews.
See [the playback research](docs/video-playback.md) for architecture and SDKs for other platforms.

### Screen sharing

Join a voice channel and select **Screenshare**, then **Choose source**. Preview the selected
display or window, set the resolution, frame rate and bitrate, and select **Start sharing**.
System audio is opt-in, with its own bitrate and volume. **Screen shares** shows the current
channel’s streams and provides Watch, mute, fullscreen and stop controls. Capture choices are
saved on the device.

The default `screen-share` feature uses GStreamer 1.22 or later. The client reuses Korero’s signed-in
signaling session and sends media through the existing mediasoup server over DTLS-SRTP.
Automatic codec selection prefers hardware encoders and keeps frames in GPU memory when capture
and encoding support it. The encoder can lower the bitrate when WebRTC reports packet loss or
high latency. Set a codec preference or hide your local preview in **Screen sharing** settings.

| Platform | Capture and audio |
| --- | --- |
| Wayland | PipeWire and the desktop’s XDG ScreenCast portal. Capture can use DMA-BUF with compatible plugins and falls back to shared memory. |
| X11 | X11 displays and windows via `ximagesrc`. |
| Windows | DXGI display capture and Windows Graphics Capture for windows. Uses Direct3D 12 when the plugins support it, with Direct3D 11 as a fallback. WASAPI process loopback requires Windows build 20348 or later. |
| macOS | ScreenCaptureKit on macOS 12.3 or later. System audio requires macOS 13 or later. Enable Screen Recording when macOS prompts. |

Linux system audio uses the default output’s PulseAudio-compatible monitor and includes Korero’s
playback. On Windows and macOS, window shares capture the selected application’s audio and display
shares exclude Korero’s own audio. On Fedora, install the SDK and plugins:

```sh
sudo dnf install gstreamer1-devel gstreamer1-plugins-base-devel \
  gstreamer1-plugins-bad-free-devel gstreamer1-plugins-good \
  libnice-gstreamer1 pipewire-gstreamer libX11-devel
```

An H.264 encoder and decoder such as OpenH264 or a supported hardware plugin add H.264 support.
Windows and macOS use the [official GStreamer runtime and development SDK](https://gstreamer.freedesktop.org/download/).
Build with `--no-default-features --features screen-share` to enable screen sharing by itself.

The pipelines and platform adapters live in [`korero-screen`](crates/korero-screen).
GPUI uploads decoded frames through its GPU image renderer. On macOS, the local preview can pass
ScreenCaptureKit’s IOSurface directly to GPUI. Incoming frames use a bounded BGRA upload because
the pinned GPUI release exposes native texture import through CoreVideo surfaces only.

### Building with voice

Voice is the `voice` Cargo feature, which is on by default. On Linux and macOS, the prebuilt
libwebrtc bundles Chromium's libc++, and `.cargo/config.toml` uses `tools/clang++` to compile
against those headers. Fetch the pinned dependencies before the first build.

```sh
sudo dnf install clang            # any recent clang; KORERO_CLANGXX picks a specific binary
scripts/fetch-media-deps.sh       # pinned downloads into third_party/media (about 600 MB on disk)
```

The script supports Linux x64 and has pinned macOS builds that haven't been tested yet.
Set `KORERO_MEDIA_DEPS` to an absolute path to store the dependencies elsewhere.
`cargo build --no-default-features` builds the core client with chat and notification sounds.

#### Windows 11 x64 voice preview

Install the Rust MSVC toolchain, Visual Studio Build Tools with C++ and a Windows SDK that
includes `fxc.exe` and the "C++ Clang Compiler for Windows" component (put its `clang-cl` first on PATH; a standalone LLVM older than the one Visual Studio ships may be rejected by the MSVC STL), Git, PowerShell 7.4 or newer, and 7-Zip.
Run these commands from `frontend-rust`.

```powershell
rustup target add x86_64-pc-windows-msvc
./scripts/fetch-media-deps.ps1
cargo run --locked --release --target x86_64-pc-windows-msvc --no-default-features --features voice
```

The PowerShell script checks the Windows libwebrtc archive's SHA-256 and uses the same source
commits for libmediasoupclient and libsdptransform as the Unix script. The Windows archive uses
the Microsoft C++ standard library and static release CRT. Use a separate `KORERO_MEDIA_DEPS`
directory if you build both native Windows and WSL clients.

Download `native-desktop-windows-x64` from a successful **Native desktop client** Actions run.
Run the `.exe` installer, or extract the portable zip and launch `korero-gpui.exe` alongside
its `assets` and DLLs. Windows builds use the core desktop app with the `voice` feature.

To verify the preview on Windows 11, join a channel on a Linux-hosted Kōrero server with an
Electron peer. Confirm both users can hear each other. In **Settings → Audio**, test the default
and a second device, switch devices during a call, and check **Listen to microphone** and the
meter. With the app in the background, verify push-to-talk starts on press and stops on release.
Exercise toggle-to-talk, voice activation, mute, deafen, processing and volume changes, and
reconnect. Unplug a saved device and rejoin to check the default fallback. Disable **Let desktop
apps access your microphone** in Windows Microphone settings and rejoin to check that Korero shows
the microphone error while the peer stays audible. Restore microphone access, then verify that
leaving the call or quitting stops capture.

### Packages

The **Native desktop client** workflow builds packages for pull requests that touch the client,
on manual runs and when another workflow calls it. Release tags set the package version; other
runs use the Cargo version with a `-dev.<run number>` suffix.

| Platform | Artifact | Contents |
| --- | --- | --- |
| Linux x64 | `native-desktop-linux-x64` | deb and rpm, which install to `/opt/korero-gpui` and depend on the system GStreamer, and an AppImage that bundles GStreamer and its plug-ins |
| Windows x64 | `native-desktop-windows-x64` | Per-user NSIS installer and portable zip |

To package locally after a release build, install `patchelf` and [nfpm](https://nfpm.goreleaser.com)
and run `scripts/package-linux.sh <version>`, or `./scripts/package-windows.ps1 -Version <version>`
with NSIS on PATH. Packages go in `dist/`. The packaging files are in `packaging/`.

### Tests

```sh
cargo test --workspace
# Against a real backend; needs `bun` and the repository's backend dependencies installed:
cargo test -p korero-client --test backend -- --ignored --test-threads 3
cargo test -p korero-client --test chat_backend -- --ignored
cargo test -p korero-media --test backend -- --ignored   # tone end to end through the server
cargo test -p korero-voice --test backend -- --ignored   # two voice managers: mute, deafen, restart
cargo run -p korero-media --example devices              # list the platform's audio devices
# Uses a private X11 display to test H.264 and VP8 through mediasoup.
xvfb-run -a env -u WAYLAND_DISPLAY -u XDG_SESSION_TYPE cargo test -p korero-screen --test backend -- --ignored
```

### Linux build dependencies (Fedora)

```sh
sudo dnf install libxkbcommon-devel libxkbcommon-x11-devel wayland-devel libxcb-devel \
  fontconfig-devel vulkan-loader-devel openssl-devel alsa-lib-devel
```

If `libxkbcommon-x11-devel` is missing, `build.rs` links against the runtime library
(`libxkbcommon-x11.so.0`) instead and prints a cargo warning, so the build still works.

The UI uses Inter when it’s installed and otherwise falls back to a system sans-serif font.

## What's covered

| Svelte source | GPUI module |
| --- | --- |
| `app.css` design tokens | `src/theme.rs` |
| `ui/button`, `Input`, `Checkbox`, `SelectField`, `SliderField`, `Avatar`, `settings-card`, `workspace-header` | `src/ui.rs` |
| `routes/+layout.svelte` (shell, pane dividers) | `src/app.rs` |
| `ServerRail.svelte`, `ContactsPane.svelte` | `src/workspace/rail.rs` |
| `ChannelPane.svelte`, `ChannelMember.svelte`, `VoiceToolbar.svelte` | `src/workspace/channels.rs` |
| `ChatView.svelte`, `ChatMessage.svelte`, `ChatComposer.svelte`, attachment viewer | `src/workspace/chat/`, `src/state/chat/` |
| `CapturePicker.svelte`, `ScreenSharing.svelte`, `ScreenShareViewer.svelte` | `src/screen/` |
| `ServerAdministration.svelte` (all 7 tabs) | `src/workspace/server_settings/` |
| `ChannelForm.svelte`, `ChannelPermissions.svelte` | `src/workspace/channel_settings.rs` |
| `routes/settings/*` (all 10 pages and the nav) | `src/settings.rs` |
| `Modal.svelte`, `ConnectServerModal`, `AccountSetup`, password, delete, AFK and safety-code dialogs | `src/modals.rs` |

Not recreated: activities and games, camera viewers, the whiteboard, the
rich-text composer, emoji and sticker pickers, embedded web link previews, and the mobile layout.

## Known differences

- **Emoji** are monochrome SVGs in `assets/emoji/`, taken from Noto Emoji. On Linux, GPUI 0.2.2
  sends emoji to the colour emoji font, and Fedora ships it as COLRv1, which renders blank. Only the
  emoji used in `data.rs` have SVGs. To add one, export its glyph as `assets/emoji/<hex codepoint>.svg`.
- GPUI borders share one colour, so the "inset 3px primary" accents on selected rows and the red
  left edge of `.form-error` are drawn as separate bars.
- The server settings message of the day is edited as plain text.
- Icons in `assets/icons/` are Lucide SVGs, generated from `@lucide/svelte` in the frontend's
  `node_modules`.
