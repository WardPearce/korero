# Kōrero YouTube music bot

A self-hosted bot that joins a [Kōrero](../../README.md) voice channel and plays audio from YouTube and YouTube Music,
controlled with chat commands. It signs in as an ordinary Kōrero account through the official
[`korero-chat` SDK](../../sdk) and publishes audio over Kōrero's existing mediasoup/WebRTC voice path, so it works
with any Kōrero v2 server without changes to the server or to anyone's client.

```text
!play never gonna give you up
Now playing: Never Gonna Give You Up — uploaded by Rick Astley [3:33] (requested by Ana)
```

## Contents

1. [How it works](#how-it-works)
2. [Requirements](#requirements)
3. [Quick start with Docker](#quick-start-with-docker)
4. [Running without Docker](#running-without-docker)
5. [Account registration and identity](#account-registration-and-identity)
6. [Kōrero permissions](#kōrero-permissions)
7. [Configuration](#configuration)
8. [Commands](#commands)
9. [Updating yt-dlp and EJS](#updating-yt-dlp-and-ejs)
10. [Troubleshooting](#troubleshooting)
11. [Security](#security)
12. [Development and tests](#development-and-tests)
13. [Licence](#licence)

## How it works

```text
 chat: !play <link or words>
        │
        ▼
 KoreroConnection ── korero-chat SDK: login, follow command channel, join voice, reconnect
        │
        ▼
 CommandRouter ── parsing, allow-list, rate limits
        │
        ▼
 MusicController ── queue, loop modes, state, failure recovery
        │                         │
        ▼                         ▼
 YoutubeExtractor           AudioPlayer
 yt-dlp -J (metadata,       yt-dlp -o - ─pipe→ FFmpeg ─→ 48 kHz mono s16le PCM
 duration and availability            │
 checks when queued)                  ▼
                            FramePump: bounded buffer, 10 ms frames at real time, volume
                                      │
                                      ▼
                            @roamhq/wrtc RTCAudioSource → mediasoup-client (Chrome111 handler)
                                      │
                                      ▼
                            SendOnlyMediaAdapter (the SDK's SessionMediaAdapter)
                            media.capabilities → transport.create/connect → producer.create
                                      │
                                      ▼
                            Kōrero SFU → everyone in the voice channel
```

| Path | Responsibility |
| --- | --- |
| `src/index.ts` | Startup, signal handling, clean exit |
| `src/config.ts` | Environment parsing and validation |
| `src/bot/app.ts` | Wires the parts together; voice status, moderator moves, idle leave |
| `src/bot/client.ts` | One SDK client at a time; login or register, reconnect with backoff, rejoin voice |
| `src/bot/identity.ts` | Generates and stores the device key with owner-only permissions |
| `src/bot/transport.ts` | HTTPS/WebSocket with an optional certificate pin |
| `src/bot/commands.ts`, `permissions.ts` | Chat commands and who may use them |
| `src/queue/queue.ts` | Pure queue state: add, remove, shuffle, loop, advance |
| `src/queue/manager.ts` | Drives playback from the queue; recovers or skips failed tracks |
| `src/youtube/` | Input validation, yt-dlp metadata, failure descriptions |
| `src/voice/media-adapter.ts` | Send-only `SessionMediaAdapter`; follows the frontend's media sequence and permission rules |
| `src/voice/player.ts`, `audio-source.ts`, `pcm.ts` | Process pipeline, real-time frame pump, volume |
| `src/utils/` | Logging with redaction, subprocesses, limits |

### Design notes

- **WebRTC in Node.js.** The bot uses mediasoup-client's own `Chrome111` handler on top of
  [`@roamhq/wrtc`](https://github.com/WonderInventions/node-webrtc) (libwebrtc M106), which provides
  `RTCPeerConnection` and a non-standard `RTCAudioSource` that accepts 10 ms Int16 PCM frames.
  `mediasoup-client-wrtc` was evaluated and rejected: its only npm release is an empty `0.0.0` with no repository.
- **Streaming, not downloading.** YouTube binds signed stream URLs to the session that extracted them; in testing,
  fetching an extracted URL later, from FFmpeg or even from a second yt-dlp process, returned HTTP 403. So the bot
  checks a track with `yt-dlp -J` when it is queued (title, duration, availability) and, at play time, runs one yt-dlp
  process that extracts and downloads in the same session, writing to stdout. FFmpeg decodes that pipe to PCM.
  Nothing is written to disk. Each start or restart extracts afresh, so expired URLs are never reused.
- **Backpressure.** The frame pump holds at most `AUDIO_BUFFER_MS` of PCM. When it is full, FFmpeg's stdout is
  paused, the pipes fill, and both processes block; pausing playback therefore stops the download too.
- **Recovery.** A stream that fails or ends well before its duration restarts at the same position (up to twice,
  with fresh extraction). Videos YouTube refuses (unavailable, private, sign-in required) are skipped at once, so one
  bad track never blocks the queue.
- **Voice permissions** come from the latest snapshot: the adapter only publishes when the bot is not muted,
  admin-muted, deafened, admin-deafened or AFK, and passes the channel's talk-power check. The server stays
  authoritative; the bot never retries around a refusal. Playback is held, not advanced, while audio cannot be sent.
- **No duplicate connections or producers.** The SDK client is single-use, so after a drop the bot discards it and
  signs in with a fresh one. Media setup uses a generation counter (as the frontend does): a slow
  `media.transport.create` reply that arrives after a leave or restart closes the transport it created.

## Requirements

With Docker, only Docker. Without it:

- **Node.js 22.19 or newer** on Linux or macOS with glibc ≥ 2.34 on Linux (`@roamhq/wrtc` ships glibc-only
  prebuilt binaries for x64 and arm64; Alpine/musl is not supported).
- **yt-dlp with EJS**: Python 3.11+ and `pip install -U "yt-dlp[default]"`.
- **Deno 2.3+** on `PATH` (or `DENO_BIN`), used by yt-dlp to solve YouTube's JavaScript challenges.
- **FFmpeg and FFprobe**.
- Network access from the bot to the Kōrero server's HTTPS/WebSocket port (default TCP 8443), its media port
  (UDP, with TCP fallback, as announced by the server), and to YouTube over HTTPS. The bot accepts no inbound connections.

## Quick start with Docker

```sh
cd bots/music
cp .env.example .env            # fill in the server URL, channel IDs and allow-list
cp compose.example.yml compose.yml
docker compose up -d
docker compose logs -f music-bot
```

The compose file uses the published image [`wardpearce/korero-music-bot`](https://hub.docker.com/r/wardpearce/korero-music-bot)
(`linux/amd64` and `linux/arm64`; tagged with each Kōrero release and `latest`). To build it yourself, uncomment
`build: .` in `compose.yml` and run `docker compose up -d --build`, or `docker build -t korero-music-bot bots/music`.

The image (Debian trixie slim, Node 24) contains the bot, yt-dlp and yt-dlp-ejs in a pinned virtualenv, Deno,
FFmpeg and tini. It runs as the unprivileged `node` user with a read-only root filesystem; everything it writes goes
to the `/data` volume. Back that volume up: it holds the bot's account key.

To find channel IDs, open the channel in Kōrero and copy its ID from the channel settings, or ask an admin to read
them from the server's admin tools. The voice channel and the command channel may be the same channel.

## Running without Docker

```sh
cd bots/music
npm ci
npm run build
cp .env.example .env    # then edit it
set -a; . ./.env; set +a
npm start               # node dist/index.js
```

`npm run dev` runs the TypeScript sources directly (Node strips the types). Run it under a process supervisor such as
systemd with `Restart=on-failure`; the bot handles `SIGTERM` and `SIGINT` by stopping playback, killing yt-dlp and
FFmpeg, leaving voice and signing out.

## Account registration and identity

Kōrero accounts are tied to an Ed25519 device key. On first start the bot generates one with the SDK's
`generateIdentity()`, stores it in `BOT_DATA_DIR/identity.json` (directory `0700`, file `0600`), and registers an
account named `KORERO_DISPLAY_NAME`. Later starts load it with `identityFromPrivateKey()` and log in.

- If the server needs an **invitation** to register, put it in `KORERO_INVITATION` for the first start. It is not
  needed afterwards and can be removed.
- If the server has a **shared password**, set `KORERO_SERVER_PASSWORD`. Accounts that registered without an
  invitation must send it on every login, so keep it set.
- To use an existing key instead, set `KORERO_PRIVATE_KEY` (or `KORERO_PRIVATE_KEY_FILE` for Docker secrets). The
  bot then stores nothing.
- The bot refuses to read an identity file that other users can read.

Losing `identity.json` means the bot registers a new account next time.

## Kōrero permissions

Give the bot's account (or a role it holds):

| Where | Permission | Why |
| --- | --- | --- |
| Voice channel | `join` | Join the channel (and its password in `KORERO_VOICE_CHANNEL_PASSWORD`, if it has one) |
| Voice channel | `speak`, and talk power ≥ the channel's needed talk power | Publish audio |
| Command channel | `text` (shown as `canChat`) | Read commands and reply without joining that channel |

If the bot can't speak, it says why in the command channel: muted or deafened by a moderator, marked AFK, or not
enough talk power. It holds the current track until it can speak again. A moderator who moves the bot elsewhere
puts playback on hold; `!join` brings it back. The bot never publishes into a channel other than its configured one.

## Configuration

All settings are environment variables; see [`.env.example`](.env.example) for the full annotated list.
`KORERO_PRIVATE_KEY`, `KORERO_INVITATION`, `KORERO_SERVER_PASSWORD` and `KORERO_VOICE_CHANNEL_PASSWORD` can be read
from files with a `_FILE` suffix.

| Variable | Default | Meaning |
| --- | --- | --- |
| `KORERO_SERVER_URL` | — | Server address; port defaults to 8443 |
| `KORERO_TLS_FINGERPRINT` | — | `sha256/…` SPKI pin for self-signed servers (from server info) |
| `KORERO_CA_FILE` | — | Extra CA certificates (PEM) to trust |
| `KORERO_COMMAND_CHANNEL_ID`, `KORERO_VOICE_CHANNEL_ID` | — | Channel UUIDs |
| `BOT_PREFIX` | `!` | Command prefix, 1–5 characters |
| `BOT_ALLOWED_ACCOUNT_IDS` | empty | Accounts allowed to control playback |
| `BOT_ALLOW_EVERYONE` | `false` | Let anyone who can chat in the command channel control playback |
| `MAX_QUEUE_SIZE` | `50` | Waiting tracks |
| `MAX_TRACK_DURATION_SECONDS` | `7200` | Longer tracks are refused |
| `DEFAULT_VOLUME` | `50` | 0–100, on a perceptual (squared) curve |
| `MAX_PLAYLIST_ITEMS` | `25` | Tracks taken from one playlist link; `0` disables playlists |
| `IDLE_DISCONNECT_SECONDS` | `300` | Leave voice after this long idle; `0` stays |
| `EXTRACT_PER_MINUTE` | `6` | `play` requests per account per minute |
| `EXTRACT_CONCURRENCY` | `2` | yt-dlp metadata processes at once |
| `COMMANDS_PER_MINUTE` | `30` | Commands of any kind per account per minute |
| `YTDLP_COOKIES_FILE` | — | Optional cookies for content you are authorised to access |
| `LOG_LEVEL` / `LOG_FORMAT` | `info` / `text` | `debug`…`error`; `text` or `json` |

**Access control.** With `BOT_ALLOWED_ACCOUNT_IDS` empty and `BOT_ALLOW_EVERYONE` unset, the bot answers read-only
commands (`help`, `queue`, `nowplaying`, `whoami`) but refuses playback control; the startup log says so.
Members can run `!whoami` to get the ID to add. Turning on `BOT_ALLOW_EVERYONE` is an explicit decision to let
anyone who can post in the command channel control the music.

## Commands

| Command | Who | Behaviour |
| --- | --- | --- |
| `!play <link or search>` (`!p`) | Allowed | Play now if idle, otherwise queue. Accepts YouTube and YouTube Music video, Shorts and youtu.be links, playlist links (bounded), or search words (first result) |
| `!skip` (`!s`, `!next`) | Allowed | Skip the current track |
| `!stop` | Allowed | Stop and clear the queue |
| `!pause` / `!resume` | Allowed | Pause or resume |
| `!queue [page]` (`!q`) | Anyone | Current track and up to 10 queued tracks per page |
| `!nowplaying` (`!np`) | Anyone | Track, position, volume, loop mode, voice status |
| `!volume [0-100]` (`!vol`) | Allowed | Show or set the volume, applied immediately |
| `!shuffle` | Allowed | Shuffle the queued tracks |
| `!loop off\|track\|queue` | Allowed | Looping mode |
| `!remove <position>` | Allowed | Remove a queued track |
| `!clear` | Allowed | Clear the queued tracks, keeping the current one |
| `!join` / `!leave` | Allowed | Join the voice channel / stop, clear and leave |
| `!whoami` | Anyone | Your account ID |
| `!help` | Anyone | Commands you can use |

The bot only reads messages in the command channel, ignores its own messages and anything not starting with the
prefix, and posts compact replies. Notices such as "Now playing" are de-duplicated and rate-limited.

## Updating yt-dlp and EJS

YouTube changes often; keep yt-dlp current. yt-dlp's challenge solver scripts live in the separate `yt-dlp-ejs`
package, whose version **must match** the one the installed yt-dlp expects, so always update them together:

```sh
pip install -U "yt-dlp[default]"      # updates yt-dlp and the matching yt-dlp-ejs
```

Deno must be 2.3 or newer; update it with `deno upgrade` or your package manager. yt-dlp uses only Deno by default;
the bot passes `--js-runtimes deno:$DENO_BIN` explicitly.

For Docker, pull the latest published image (`docker compose pull && docker compose up -d`). The pins live in the
`Dockerfile` (`YTDLP_VERSION`, `DENO_VERSION`); to update ahead of a release, build locally with new values:

```sh
docker compose build --build-arg YTDLP_VERSION=<new version> --build-arg DENO_VERSION=<new version>
docker compose up -d
```

Check what is installed with `docker compose exec music-bot /opt/yt-dlp/bin/yt-dlp --verbose --version`; the
header lists the EJS and JavaScript runtime versions it found. The bot also logs the yt-dlp, Deno and FFmpeg
versions at startup.

## Troubleshooting

| Symptom | Likely cause and fix |
| --- | --- |
| `Configuration error: …` at startup | A required variable is missing or invalid; the message names it |
| `Could not connect … certificate` / TLS errors | Self-signed server: set `KORERO_TLS_FINGERPRINT` to the server's `sha256/…` pin, or `KORERO_CA_FILE` |
| `The server's TLS key does not match` | The pin is wrong or the server's key changed; update the pin |
| `Registration needs a valid, unused invitation` | Set `KORERO_INVITATION` for the first start |
| `The server password is wrong or missing` | Set `KORERO_SERVER_PASSWORD` |
| `This server does not allow new accounts` | Registration is disabled: get an invitation, or use an existing key |
| Bot is online but ignores commands | Check the prefix, that you post in `KORERO_COMMAND_CHANNEL_ID`, and the startup log's access line. Use `!whoami` and add your ID to `BOT_ALLOWED_ACCOUNT_IDS` |
| `I can't play audio: …` | The bot is muted, deafened, AFK or lacks talk power in the voice channel; see [permissions](#kōrero-permissions) |
| `YouTube refused access: … not a bot` | YouTube is challenging this IP. Update yt-dlp, try again later, or, only for an account you are authorised to use, provide `YTDLP_COOKIES_FILE` |
| `yt-dlp could not solve YouTube's player challenge` | yt-dlp, yt-dlp-ejs or Deno is out of date or missing; [update them together](#updating-yt-dlp-and-ejs) |
| `… is unavailable; playback will fail` in the log | The named tool isn't installed or `*_BIN` points to the wrong path |
| Tracks start slowly | Each start runs a fresh extraction (a few seconds). That is expected |

Set `LOG_LEVEL=debug` for media details: transport states, producer IDs, buffer underflows. Logs never contain keys,
passwords, tokens, cookies, HTTP headers or signed stream URLs.

### Media transport problems

- **Voice connects but no one hears anything.** The bot reaches the server's media port over UDP (or TCP). Make sure
  the Kōrero server's announced media address is reachable *from the bot's network*: a server that announces a
  LAN IP is not reachable from a bot elsewhere, and vice versa. In Docker, the bot uses the container's network;
  `network_mode: host` can help when the server announces `127.0.0.1` or a host-only address.
- **`The voice connection failed (ICE/DTLS)` repeating.** Firewalls blocking the media port, or a NAT in between.
  If the server provides TURN servers (its `media.ice_servers` setting), the bot uses them automatically.
- **Audio stutters.** Usually CPU starvation or a slow network to YouTube; `debug` logs show `Audio buffer
  underflow`. Raise `AUDIO_BUFFER_MS` and give the container more CPU.
- **Audio stops after a server restart.** The bot reconnects with backoff (up to two minutes between attempts),
  rejoins its voice channel and resumes. Kicked bots cannot sign in for 60 seconds; the bot keeps retrying.

## Security

- Commands are accepted only from the configured command channel; control commands need the allow-list (or the
  explicit `BOT_ALLOW_EVERYONE`). Read-only commands are open to anyone who can see that channel.
- Input never reaches a shell. URLs must be `youtube.com`, `music.youtube.com`, `m.youtube.com` or `youtu.be`; the bot
  extracts the video or playlist ID and passes yt-dlp a URL it builds itself, after `--`. Searches are cleaned of
  control and bidirectional characters, limited in length, and passed as one `ytsearch1:` argument. Users cannot
  choose files, executables, formats or yt-dlp options. yt-dlp runs with `--ignore-config`.
- Abuse limits: queue size, track length, playlist size, `play` requests per account, commands per account,
  concurrent yt-dlp processes (and identical requests share one), one playback pipeline at a time, timeouts on every
  extraction, bounded stdout/stderr capture, and a bounded audio buffer.
- Child processes run in their own process group and are killed (SIGTERM, then SIGKILL) when a track stops, fails,
  or the bot exits.
- The identity key lives in an owner-only file, or comes from the environment or a secrets file. Logs redact keys,
  passwords, tokens, cookies, headers and signed URLs.
- The bot opens no listening ports and has no HTTP control API.
- The Docker image runs as a non-root user and works with a read-only root filesystem, all capabilities dropped and
  `no-new-privileges` (as in `compose.example.yml`).
- Cookies are optional and off by default. Use them only for accounts and content you are entitled to access, keep
  the file in the data volume with tight permissions, and remember yt-dlp may rewrite it. The bot does not bypass
  CAPTCHAs, bot checks or other access controls.

You are responsible for using the bot in line with YouTube's Terms of Service, copyright law and the rights attached
to what you play.

## Development and tests

```sh
npm ci
npm run check        # strict TypeScript, including tests
npm test             # unit tests (node:test), no network
npm run build
```

Unit tests cover command parsing and authorisation, the queue (insertion, removal, advancement, shuffle, both loop
modes, limits), the controller (states, recovery, duration limits, concurrent requests), URL validation, yt-dlp
extraction with a mocked runner (success, no results, failures, missing metadata, timeouts, de-duplication,
concurrency), real subprocess handling (no shell, timeouts, cancellation, process-group kill), PCM framing, the frame
pump (pacing, buffer bounds, volume, underflow, end of stream, stop), the player pipeline, the media adapter
(permission states, late transport replies, media resets), configuration and identity storage, and log redaction.

**Live tests** (opt-in) start this repository's backend with Bun on random local ports and use a second Kōrero client
that consumes the bot's producer and decodes the audio with libwebrtc, checking its frequency and loudness, so they
verify audio actually arrives, not just API responses:

```sh
KORERO_LIVE_TEST=1 npm run test:live
```

- `tests/live/tone.live.test.ts` publishes a synthetic 440 Hz tone through the adapter: received at 440 Hz, volume
  changes without republishing, moderator mute closes the producer and unmute restores it, leaving releases it.
- `tests/live/bot.live.test.ts` runs the real bot process and drives it through chat: play, queue, pause (silence),
  resume, volume, skip, input rejection, bounded playlists, moderator mute, allow-list refusal, reconnecting after a
  server restart (exactly one producer afterwards), leave, and clean `SIGTERM` shutdown. A fake yt-dlp
  (`tests/fixtures/fake-yt-dlp.mjs`) serves tones through the same `-J`/`-o -` interface.
- With `KORERO_LIVE_YOUTUBE=1 YTDLP_BIN=… DENO_BIN=…` it also plays a real YouTube search.
- With `KORERO_LIVE_DOCKER_IMAGE=<image>` and `--test-name-pattern="help|real YouTube|SIGTERM"` it runs the bot
  from its container image (read-only, no capabilities) against the local server.

Live tests need Bun (for the backend), FFmpeg with libopus, and the backend's dependencies installed.

### CI/CD

- Pull requests run the bot's type check and unit tests. When anything under `bots/music/` changed, they also build
  the image and smoke-test it (yt-dlp, Deno and the native WebRTC module load).
- `.github/workflows/release-music-bot.yml` runs on `v*` tags (and manually): tests, native builds on amd64 and arm64
  runners, a smoke test of each image, then pushes `wardpearce/korero-music-bot:<tag>-<arch>` and publishes the
  multi-architecture `:<tag>` and `:latest` tags. It uses the same `DOCKERHUB_USERNAME` / `DOCKERHUB_TOKEN` secrets
  as the server and landing images.

## Licence

AGPL-3.0-only, like the rest of Kōrero. See [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md) for dependencies and
the programs the bot runs.
