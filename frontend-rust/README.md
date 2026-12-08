# Korero.chat in GPUI (UI prototype)

A recreation of the Korero.chat client's screens in Rust with [GPUI](https://crates.io/crates/gpui),
Zed's GPU-accelerated UI framework. It copies the layout, design tokens and copy from the
SvelteKit app in `../frontend`.

**This is UI only.** It doesn't connect to a server, use audio or store anything. The data comes
from `src/data.rs`. Navigation works: you can switch servers, channels, settings pages, admin tabs
and contacts, and open the dialogs. Checkboxes, theme tiles, tree collapsing and the mute, deafen
and AFK toggles change only what's on screen.

## Run

```sh
cargo run
```

Open a page or dialog directly with `--view`:

```sh
cargo run -- --view admin-roles
```

Views: `chat`, `dm`, `server-settings`, `admin-users`, `admin-roles`, `admin-metrics`,
`admin-audit`, `admin-invitations`, `admin-emojis`, `channel-settings`, `general`, `appearance`,
`chat-settings`, `audio`, `shortcuts`, `account`, `identity`, `notifications`, `speech`, `update`,
`sign-in`, `connect`, `create-channel`, `join-password`, `delete-channel`, `afk`, `safety-code`.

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
- Text inputs are static boxes. They show values and placeholders but don't take keyboard input.
- Icons in `assets/icons/` are Lucide SVGs, generated from `@lucide/svelte` in the frontend's
  `node_modules`.

## Vendored `xattr`

gpui 0.2.2 depends on `xattr` 0.2.3 (through `zed-async-tar`). That version doesn't compile
against current `libc`, which dropped `ENOATTR` on Linux. `vendor/xattr` is a copy with one line
changed to use `ENODATA`, which has the same value. `Cargo.toml` patches it in. Remove the patch
once gpui stops depending on this version.
