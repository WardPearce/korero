<div align="center">
  <img src="landing/static/favicon.svg" width="120" alt="Korero.chat logo" />
  <h1>Korero.chat</h1>
  <blockquote>A self-hosted, voice-first server with an open protocol and clients for desktop & mobile.</blockquote>
  <br />

[![License](https://img.shields.io/github/license/WardPearce/korero)](LICENSE)
[![Latest release](https://img.shields.io/github/v/release/WardPearce/korero)](https://github.com/WardPearce/korero/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/WardPearce/korero/total)](https://github.com/WardPearce/korero/releases)
[![Stars](https://img.shields.io/github/stars/WardPearce/korero)](https://github.com/WardPearce/korero/stargazers)
</div>

---

# Table of Contents

- [App previews](#app-previews)
- [Features](#features)
- [Quick deploy](#quick-deploy)
- [Run a standalone server](#run-a-standalone-server)
- [Docker deployment](#docker-deployment)
- [Manage a server](#manage-a-server)
- [Share and chat](#share-and-chat)
- [Develop](#develop)
- [Documentation](#documentation)
- [Contributing](#contributing)
- [License](#license)

# App previews

![Desktop workspace with members in voice channels, a pinned message, reactions, a reply and an inline voice memo](docs/previews/voice-and-chat.png)

| Watch Party | Collaborative Whiteboard |
| :---: | :---: |
| [![Watch Party with playback controls below a YouTube video, a shared queue and a SponsorBlock toggle](docs/previews/watch-party.png)](docs/previews/watch-party.png) | [![Two participants planning a game night on a Whiteboard with shapes, arrows and a shared cursor](docs/previews/whiteboard.png)](docs/previews/whiteboard.png) |

|                                                                                                   Server settings                                                                                                   |                                                                                   Encrypted direct messages on mobile                                                                                   |
| :-----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------: | :-----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------: |
| <a href="docs/previews/server-settings.png"><img src="docs/previews/server-settings.png" width="288" alt="Server settings showing the message of the day, default role, voice bitrate, attachment limit and AFK timer" /></a> | <a href="docs/previews/mobile-direct-messages.png"><img src="docs/previews/mobile-direct-messages.png" width="240" alt="Mobile encrypted conversation showing the safety code control and a file attachment" /></a> |

# Features

- **Voice**
  - WebRTC SFU with Opus, configurable per server and per channel
  - End-to-end encryption for voice, screen shares and cameras, enabled by default in the new-channel form
  - Verify call participants with the same safety codes as direct messages
  - Automatic voice activation, push-to-talk or toggle-to-talk, with system-wide talk, whisper and voice controls on desktop while in a voice channel
  - Noise suppression (FastEnhancer on desktop) and a noise gate
  - Whisper to another channel while staying in your room
  - Speaking indicators within your voice channel and a configurable automatic AFK timer
- **Video**
  - Screenshare with resolution, frame rate, bitrate and source audio options
  - Share audio from selected applications on Windows 11 and Linux, with live per-app volume and mute
  - Camera video alongside screenshare, and pop-out windows for shared screens
- **Voice-channel activities**
  - Play chess, backgammon and tic-tac-toe with ready-up lobbies, spectators and rematches
  - Watch Party synchronises YouTube and direct HTTPS video playback, with a shared queue, fullscreen and optional skipping of YouTube sponsor segments via SponsorBlock
  - Whiteboard supports live collaborative drawing with shapes, text, sticky notes, shared cursors and PNG or SVG export
  - Server and channel permissions control who can start, join, spectate and manage activities
- **Chat**
  - Rich-text composer with replies, reactions, mentions, pins, search and message editing
  - Custom emojis and stickers, managed per server
  - Up to 10 file attachments per message
  - Link previews and rich embeds, including X/Twitter posts
  - Typing indicators, pokes and individually configurable notification sounds
  - Hold-to-record voice memos and inline audio playback in channels and direct messages
  - Spoken notification sounds out of the box, plus reading messages and pokes aloud with on-device Kokoro text-to-speech
  - Chat in any channel you can read, without joining it
  - End-to-end encrypted direct messages and attachments, with safety codes
  - Offline delivery and optional message persistence with paged history
- **Accounts and identity**
  - Public-key (Ed25519) accounts and persistent device sessions
  - Optional hosted account with an encrypted identity, server backup and recovery codes
  - Review and revoke your sessions on each server
  - Link a phone by scanning a QR code
- **Server administration**
  - Hierarchical channels with passwords, bitrate overrides and drag-and-drop ordering
  - Multiple roles per member, with per-channel permission overrides
  - Rename any role, including built-in ones, and choose which roles show as badges
  - Moderation, invitations, message of the day and an audit log
  - Live metrics for connections, bandwidth and storage
  - Direct-IP HTTPS and WebSocket signalling with TLS fingerprint verification
- **Desktop and mobile**
  - Electron app for Windows, macOS and Linux with automatic updates and start on boot
  - Capacitor app for Android, with an iOS project you can build yourself
- **Open**
  - The [v2 protocol](docs/protocol.md) and [TypeScript SDK](sdk/) support independent clients and bots
  - Bun/Elysia server in [`backend/`](backend/), SvelteKit client for Electron, Capacitor and browsers in [`frontend/`](frontend/)

# Quick deploy

On a Linux host, the install script asks for the important settings from
[`server.example.toml`](backend/server.example.toml), writes the configuration and starts the
server with Docker Compose or as a systemd service running the release binary.

```sh
curl -fsSL https://raw.githubusercontent.com/WardPearce/korero/main/scripts/install.sh | sudo bash
```

Run it again to update; it offers to keep the existing configuration and never deletes data.
Pass options after `bash -s --`:

| Option                  | Effect                                                                             |
| ----------------------- | ---------------------------------------------------------------------------------- |
| `--docker` / `--binary` | Choose the deploy method without asking                                            |
| `--dry-run`             | Print the files it would write, then exit                                          |
| `--yes`                 | Accept every default; set `KORERO_PUBLIC_ADDRESS` and optionally `KORERO_PASSWORD` |
| `--dir PATH`            | Docker project directory (default `/opt/korero`)                                   |
| `--version TAG`         | Release tag to deploy (default latest)                                             |

For example, `curl -fsSL … | sudo bash -s -- --docker --dry-run`. Read
[the script](scripts/install.sh) before running it, or set things up by hand below.

# Run a standalone server

Verify the release's SHA-256 checksums and run the binary for your architecture on Linux.

```sh
sha256sum --ignore-missing -c SHA256SUMS
chmod +x voice-server-linux-amd64
./voice-server-linux-amd64
```

The server creates its data directory, Lobby, TLS identity and a first-owner setup token.
Share the signalling address (the port defaults to 8443, e.g. `192.168.1.100`) and the TLS public-key
fingerprint over a trusted channel. Forward TCP 8443 and UDP/TCP 8444 where needed.
See [Compatibility](docs/compatibility.md) for verified host requirements.

# Docker deployment

Set the announced address to a host IP that clients can reach.

```sh
docker compose up -d --build
```

To keep the full `server.toml` in Compose, set `VOICE_CONFIG` to the TOML document itself
(it starts with a `[section]` or `#` comment) instead of mounting a file. Keep it to one
continuous block, with no blank lines.

```yaml
services:
  voice-server:
    image: wardpearce/korero-server:latest
    restart: unless-stopped
    ports:
      - "8443:8443/tcp"
      - "8444:8444/udp"
      - "8444:8444/tcp"
    volumes:
      - voice-data:/data
    environment:
      VOICE_DATA_DIR: /data
      VOICE_CONFIG: |
        [server]
        name = "My Kōrero server"
        registration = "invitation"
        # Shared password for sign-in and registration; "" disables it.
        # Invitations still work without it. Set VOICE_SERVER_PASSWORD
        # instead to keep the secret out of this file.
        password = ""
        # The public IP or hostname clients use for HTTPS/WSS.
        public_addresses = ["203.0.113.10"]
        [media]
        # The public IP or hostname clients can reach the media port on.
        announced_address = "203.0.113.10"
        # Voice quality in bits per second (32000-128000).
        target_audio_bitrate = 64000
        [messaging]
        # Keep message history for one week.
        retention_hours = 168
volumes:
  voice-data:
```

Every setting is optional, so drop any line to keep its default. `server.password` is a
shared password for sign-in and registration, and `server.registration` controls who may
create an account. See [Deployment](docs/deployment.md) for LAN, IPv6, VPN, NAT and backup
instructions.

# Manage a server

Right-click a connected server and choose **Server settings** to set the message of the day,
default role, default Opus bitrate, attachment limit, roles and permissions, custom emojis and
stickers, and to browse the audit log and live server metrics. Any role can be renamed, and a role
can be hidden from member badges. Right-click a channel to change its password, bitrate or
per-role permissions.

To use `--config ./server.toml`, start the server from `backend/`. Host-side TOML changes apply
after a restart, and environment overrides take precedence. To administer from a browser, serve the
frontend over HTTPS or localhost and add its origin to `server.origins`.

# Share and chat

- **Encrypted calls:** look for the lock beside the channel name. In the call view, use **Verify** to compare a participant’s safety code in person or over a trusted channel. Verification is shared with direct messages on this device. Channel chat is server-readable.
- **Files:** attach up to 10 files per message, each up to 4 MiB by default; admins can raise this in **Server settings → Overview** up to the server's attachment storage pool (`limits.stored_attachment_bytes`, 2 GiB by default).
- **Direct messages:** compare safety codes with your contact before reading or sending. Without persistence, the server deletes each message once delivered, or after `messaging.offline_delivery_hours`.
- **Screenshare and camera:** choose **Screenshare** or **Turn on camera**, adjust quality and start when ready. Available sources depend on your browser and OS.
  On Windows 11 and Linux desktop, choose **Selected applications** under **Screen share audio** to include individual apps and set the volume viewers hear for each. Start playback in each app so it appears in the list. Linux requires `pactl` and `parec` (in `pulseaudio-utils` on Debian and Fedora), plus PulseAudio or PipeWire’s PulseAudio service.
- **Shortcuts:** use **Settings → Shortcuts** to set keys for microphone mute, deafen, AFK, talk, and whisper. Set the microphone input mode in **Settings → Audio**. Whisper defaults to **Alt+B**.

# Develop

Use Bun 1.4.5 and a Linux native build toolchain. On Debian 13 the worker needs
`build-essential ca-certificates libssl-dev meson ninja-build pkg-config`.

```sh
cd backend
bun install --frozen-lockfile --ignore-scripts
bun run prepare:worker
bun run check
bun run test
bun run start
```

For the client, run `bun run electron:dev` in `frontend/` on Linux x86_64, or `bun run mobile:sync`
to prepare the Android and iOS projects. See the [client build guide](docs/frontend-architecture.md).
Use `bun run db:generate --name=NAME` in `backend/` to generate a Drizzle migration.

# Documentation

- [Architecture](docs/architecture.md)
- [Protocol](docs/protocol.md)
- [Authentication](docs/authentication.md)
- [Server identity and desktop trust](docs/server-identity.md)
- [Deployment and backups](docs/deployment.md)
- [Security](docs/SECURITY.md)
- [Compatibility and measurements](docs/compatibility.md)
- [Client architecture and build](docs/frontend-architecture.md)
- [Releasing](docs/releasing.md)
- [Server third-party notices](backend/THIRD_PARTY_NOTICES.md)

# Contributing

Contributions are welcome. Start with these guides:

- [Architecture](docs/architecture.md)
- [Client architecture and build](docs/frontend-architecture.md)
- [Security](docs/SECURITY.md)

# License

Korero.chat is licensed under the [AGPL-3.0](LICENSE).

Watch Party's controlling client requests segment timings for the current YouTube video from [SponsorBlock](https://sponsor.ajay.app/). The data is licensed under [CC BY-NC-SA 4.0](https://creativecommons.org/licenses/by-nc-sa/4.0/).

The Watch Party preview shows *Big Buck Bunny*, © 2008 Blender Foundation / [Big Buck Bunny](https://peach.blender.org/), licensed under [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/).
