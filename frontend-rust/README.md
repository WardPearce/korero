# Korero.chat native client (GPUI)

The Korero.chat desktop client in Rust with [GPUI](https://crates.io/crates/gpui), Zed's
GPU-accelerated UI framework. Its layout, design tokens and copy follow the SvelteKit app in
`../frontend`. Networking is in [`crates/korero-client`](crates/korero-client), which doesn't
depend on GPUI. See [`docs/native-client.md`](docs/native-client.md) for the design and status.

## Live and demo mode

`cargo run` starts the **live** client. It talks to real Korero.chat servers:

- a local identity (Ed25519 key in the OS credential store), created or restored from a backup;
- connecting by address or invitation link, with certificate pinning and approval;
- owner setup, login and registration (server password, invitation code);
- saved servers and device sessions that resume on relaunch;
- the channel tree, members, roles, presence and online counts from the server;
- joining and leaving voice channels (including password-protected ones), mute, deafen and AFK;
- automatic reconnection that restores your channel and presence.

**Not implemented yet in live mode:** audio (joining a channel takes the seat but sends and plays
nothing), text chat, direct messages, hosted accounts and device linking, administration,
screen sharing and the settings pages' effects. These show a notice or keep their static UI.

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

### Tests

```sh
cargo test --workspace
# Against a real backend; needs `bun` and the repository's backend dependencies installed:
cargo test -p korero-client --test backend -- --ignored --test-threads 3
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
