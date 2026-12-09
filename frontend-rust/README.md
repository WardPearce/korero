# Korero.chat native client (GPUI)

The Korero.chat desktop client in Rust with [GPUI](https://crates.io/crates/gpui), Zed's
GPU-accelerated UI framework. Its layout, design tokens and copy follow the SvelteKit app in
`../frontend`. Networking is in [`crates/korero-client`](crates/korero-client), which doesn't
depend on GPUI. Voice uses [`crates/korero-media`](crates/korero-media) (libwebrtc and
libmediasoupclient through a C++ bridge) and [`crates/korero-voice`](crates/korero-voice), which
runs a call from session events. See [`docs/native-client.md`](docs/native-client.md) for the design and status.

## Live and demo mode

`cargo run` starts the **live** client. It talks to real Korero.chat servers:

- a local identity (Ed25519 key in the OS credential store), created or restored from a backup;
- connecting by address or invitation link, with certificate pinning and approval;
- owner setup, login and registration (server password, invitation code);
- saved servers and device sessions that resume on relaunch;
- the channel tree, members, roles, presence and online counts from the server;
- voice: joining and leaving channels (including password-protected ones), sending and hearing
  audio, mute, deafen and AFK, speaking indicators, and recovery after the connection drops;
- Audio settings: microphone and playback devices, input and output levels, a microphone
  preview with a level meter, the input modes (automatic voice activation, open microphone,
  voice activity with a threshold, push-to-talk and toggle-to-talk), the noise gate, and the
  echo cancellation, noise suppression and automatic gain toggles. Changes apply to the running
  call;
- the talk shortcut (Shortcuts page). GPUI has no global hotkeys, so it works only while the
  Korero.chat window is focused, and push-to-talk releases when the window loses focus;
- per-person volume (right-click a member in your voice channel), saved per server;
- Account settings: display name and signed-in sessions, with revoke;
- select all, copy and cut in text fields;
- automatic reconnection that restores your channel and presence.

**Not implemented yet in live mode:** text chat, direct messages, hosted accounts and device
linking, administration, screen sharing, the voice control shortcuts (mute, deafen, AFK, leave)
and whisper shortcut, game audio, the Identity page (still sample data) and the other settings
pages' effects. These show a notice or keep their static UI.

`cargo run -- --demo` shows every screen with the sample data in `src/data.rs` and no network.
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
owner-only `secrets.json` in the profile directory and the identity dialog says so.

`KORERO_GPUI_AUDIO=synthetic` replaces the microphone with a 440 Hz test tone and plays nothing,
for testing voice without audio hardware. The tone is steady, so noise suppression removes most
of it. Turn noise suppression off to see the speaking indicator on other clients.

### Building with voice

Voice is the `voice` cargo feature, which is on by default. It links a prebuilt libwebrtc that
bundles Chromium's libc++, so all C++ in the client is compiled with clang against those headers.
`.cargo/config.toml` sets `CXX` to `tools/clang++`, a wrapper that does this. Before the first
build:

```sh
sudo dnf install clang            # any recent clang; KORERO_CLANGXX picks a specific binary
scripts/fetch-media-deps.sh       # pinned downloads into third_party/media (about 600 MB on disk)
```

The script supports Linux x64 and has pinned macOS builds that haven't been tested yet.
`KORERO_MEDIA_DEPS` points the build at the dependencies somewhere else. To build without voice:
`cargo build --no-default-features`. Joining a channel still takes the seat, but no audio is
sent or played.

### Tests

```sh
cargo test --workspace
# Against a real backend; needs `bun` and the repository's backend dependencies installed:
cargo test -p korero-client --test backend -- --ignored --test-threads 3
cargo test -p korero-media --test backend -- --ignored   # tone end to end through the server
cargo test -p korero-voice --test backend -- --ignored   # two voice managers: mute, deafen, restart
cargo run -p korero-media --example devices              # list the platform's audio devices
```

### Linux build dependencies (Fedora)

```sh
sudo dnf install libxkbcommon-devel libxkbcommon-x11-devel wayland-devel libxcb-devel \
  fontconfig-devel vulkan-loader-devel openssl-devel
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
| `ChatView.svelte`, `ChatMessage.svelte`, `ChatComposer.svelte`, `ContactConversation.svelte` | `src/workspace/chat.rs` |
| `ServerAdministration.svelte` (all 7 tabs), `ChannelForm.svelte` | `src/workspace/admin.rs` |
| `routes/settings/*` (all 10 pages and the nav) | `src/settings.rs` |
| `Modal.svelte`, `ConnectServerModal`, `AccountSetup`, password, delete, AFK and safety-code dialogs | `src/modals.rs` |

Not recreated: activities and games, screen-share and camera viewers, the whiteboard, emoji and
sticker pickers, context menus, tooltips, popovers (search and pins), and the mobile layout.

## Known differences

- **Emoji** are monochrome SVGs in `assets/emoji/`, taken from Noto Emoji. On Linux, GPUI 0.2.2
  sends emoji to the colour emoji font, and Fedora ships it as COLRv1, which renders blank. Only the
  emoji used in `data.rs` have SVGs. To add one, export its glyph as `assets/emoji/<hex codepoint>.svg`.
- GPUI borders share one colour, so the "inset 3px primary" accents on selected rows and the red
  left edge of `.form-error` are drawn as separate bars.
- Only the dialogs that live mode needs have working text inputs (typing, backspace, paste).
  The rest are static boxes.
- Icons in `assets/icons/` are Lucide SVGs, generated from `@lucide/svelte` in the frontend's
  `node_modules`.

## Vendored `xattr`

gpui 0.2.2 depends on `xattr` 0.2.3 (through `zed-async-tar`). That version doesn't compile
against current `libc`, which dropped `ENOATTR` on Linux. `vendor/xattr` is a copy with one line
changed to use `ENODATA`, which has the same value. `Cargo.toml` patches it in. Remove the patch
once gpui stops depending on this version.
