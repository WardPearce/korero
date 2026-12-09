# Kōrero YouTube music bot

A self-hosted bot that joins a [Kōrero](../../README.md) voice channel and plays audio from YouTube and YouTube Music,
controlled with chat commands. It signs in as an ordinary Kōrero account through the official
[`korero-chat` SDK](../../sdk) and publishes audio over Kōrero's existing mediasoup/WebRTC voice path, so it works
with any Kōrero v2 server without changes to the server or to anyone's client.

```text
!play never gonna give you up
▶️ Now playing: Never Gonna Give You Up — uploaded by Rick Astley [3:33] · requested by @Ana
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
 KoreroConnection ── korero-chat SDK: login, join its channel, follow that chat, reconnect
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
(`linux/amd64` and `linux/arm64`; `latest` follows `main`, and every build is also tagged `sha-<commit>`). To build it yourself, uncomment
`build: .` in `compose.yml` and run `docker compose up -d --build`, or `docker build -t korero-music-bot bots/music`.

The image (Debian trixie slim, Node 24) contains the bot, yt-dlp and yt-dlp-ejs in a pinned virtualenv, Deno,
FFmpeg and tini. It runs as the unprivileged `node` user with a read-only root filesystem; everything it writes goes
to the `/data` volume. Back that volume up: it holds the bot's account key.

### Which channel the bot uses

On start the bot joins a channel and listens for commands in **that channel's chat**; it plays music there too.
Without `KORERO_CHANNEL_ID` it joins the first channel, in the server's order, that it may join without a password
(normally the Lobby). Set `KORERO_CHANNEL_ID` (and `KORERO_CHANNEL_PASSWORD` if needed) to choose one; if that channel
is unavailable it falls back to the first accessible one.

The channel the bot is in is its home. If a moderator moves it, the new channel becomes its home: the music carries on
there and commands are taken from that chat. `!leave` takes it out of voice, but it keeps following the channel's
chat, so `!join` or `!play` there brings it back. After a reconnect it rejoins its home channel.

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
| Its channel | `join` | Join the channel (a password-protected one only via `KORERO_CHANNEL_ID` + `KORERO_CHANNEL_PASSWORD`) |
| Its channel | `speak`, and talk power ≥ the channel's needed talk power | Publish audio |
| Its channel | `text` | Read commands and reply, including after `!leave` |

The bot joins the first channel where it has `join`, so to keep it out of some channels, deny `join` there or set
`KORERO_CHANNEL_ID`. If the bot can't speak, it says why in its channel: muted or deafened by a moderator, marked AFK,
or not enough talk power. It holds the current track until it can speak again.

## Configuration

All settings are environment variables; see [`.env.example`](.env.example) for the full annotated list.
`KORERO_PRIVATE_KEY`, `KORERO_INVITATION`, `KORERO_SERVER_PASSWORD` and `KORERO_CHANNEL_PASSWORD` can be read
from files with a `_FILE` suffix.

| Variable | Default | Meaning |
| --- | --- | --- |
| `KORERO_SERVER_URL` | — | Server address; port defaults to 8443 |
| `KORERO_TLS_FINGERPRINT` | trust on first use | `sha256/…` SPKI pin for self-signed servers (from server info); see [TLS](#tls-certificates) |
| `KORERO_CA_FILE` | — | Extra CA certificates (PEM) to trust |
| `KORERO_CHANNEL_ID` | first accessible | Channel to join on start (UUID); commands come from its chat |
| `KORERO_CHANNEL_PASSWORD` | — | Password for that channel, if it has one |
| `BOT_PREFIX` | `!` | Command prefix, 1–5 characters |
| `BOT_ALLOWED_ACCOUNT_IDS` | empty | Accounts allowed to control playback |
| `BOT_ALLOW_EVERYONE` | `false` | Let anyone who can chat in the bot's channel control playback |
| `MAX_QUEUE_SIZE` | `50` | Waiting tracks |
| `MAX_TRACK_DURATION_SECONDS` | `7200` | Longer tracks are refused |
| `DEFAULT_VOLUME` | `50` | 0–100, on a perceptual (squared) curve |
| `MAX_PLAYLIST_ITEMS` | `25` | Tracks taken from one playlist link; `0` disables playlists |
| `IDLE_DISCONNECT_SECONDS` | `0` | Leave voice after this long idle; `0` stays |
| `EXTRACT_PER_MINUTE` | `6` | `play` requests per account per minute |
| `EXTRACT_CONCURRENCY` | `2` | yt-dlp metadata processes at once |
| `COMMANDS_PER_MINUTE` | `30` | Commands of any kind per account per minute |
| `YTDLP_COOKIES_FILE` | — | Optional cookies for content you are authorised to access |
| `LOG_LEVEL` / `LOG_FORMAT` | `info` / `text` | `debug`…`error`; `text` or `json` |

**Access control.** With `BOT_ALLOWED_ACCOUNT_IDS` empty and `BOT_ALLOW_EVERYONE` unset, the bot answers read-only
commands (`help`, `queue`, `nowplaying`, `whoami`) but refuses playback control; the startup log says so.
Members can run `!whoami` to get the ID to add. Turning on `BOT_ALLOW_EVERYONE` is an explicit decision to let
anyone who can post in the bot's channel control the music.

The earlier `KORERO_COMMAND_CHANNEL_ID` and `KORERO_VOICE_CHANNEL_ID` settings are gone; the bot refuses to start
if they are set, so an old `.env` doesn't silently behave differently.

## Commands

| Command | Who | Behaviour |
| --- | --- | --- |
| `!play <link or search>` (`!p`) | Allowed | Play now if idle, otherwise queue. Accepts YouTube and YouTube Music video, Shorts and youtu.be links, playlist links (bounded), or search words (first result). A video link opened from a playlist (`watch?v=…&list=…`) queues that playlist starting at the video; mixes (`list=RD…`), Liked videos and Watch later stay a single video |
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
| `!join` / `!leave` | Allowed | Rejoin voice in its channel / stop, clear and leave voice (it keeps listening to the chat) |
| `!whoami` | Anyone | Your account ID |
| `!help` | Anyone | Commands you can use |

The bot only reads messages in its own channel, ignores its own messages and anything not starting with the
prefix, and posts compact, formatted replies (bold titles linking to the video). `!play` is acknowledged at once
with a "Searching…" message that is edited as the request progresses: into "Found …" (or "Loaded 25 tracks from …"),
and, when the request started playback, into "Now playing …" once the audio starts, so one request makes one
message. A track that was queued behind others gets a new "Now playing" notice when its turn comes. "Now playing"
mentions whoever requested the track, so they are notified when it starts. Notices are de-duplicated and rate-limited.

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
| `The TLS key of … changed since the bot first trusted it` | The server's certificate key changed. If it was regenerated on purpose (for example after wiping its data), delete `known-servers.json` from the data directory or set `KORERO_TLS_FINGERPRINT`; otherwise investigate before reconnecting |
| `Could not connect … certificate` / TLS errors | A pin or `KORERO_CA_FILE` that doesn't match the server; check the values |
| `The server's TLS key does not match` | The pin is wrong or the server's key changed; update the pin |
| `Registration needs a valid, unused invitation` | Set `KORERO_INVITATION` for the first start |
| `The server password is wrong or missing` | Set `KORERO_SERVER_PASSWORD` |
| `This server does not allow new accounts` | Registration is disabled: get an invitation, or use an existing key |
| Bot is online but ignores commands | Post in the chat of the channel the bot is in (the log line `Listening for commands` names it) and check the prefix and the startup log's access line. Use `!whoami` and add your ID to `BOT_ALLOWED_ACCOUNT_IDS` |
| `I couldn't join any channel` | The bot lacks `join` on every channel without a password; grant it, or set `KORERO_CHANNEL_ID` and `KORERO_CHANNEL_PASSWORD` |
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

### TLS certificates

Kōrero servers often use self-signed certificates. With no TLS settings, the bot:

1. accepts a certificate that validates normally (a public CA, and the host name matches), without pinning it, so
   routine renewals keep working;
2. otherwise trusts the certificate on first connection, logs its fingerprint with a warning, and saves the key's pin
   to `BOT_DATA_DIR/known-servers.json` (owner-only);
3. from then on requires that key. If it changes, the bot stops with an error instead of connecting, because that is
   what an interception would look like.

Compare the logged fingerprint with the one the server shows (server info, or `GET /api/v1/server/info`). To skip the
first-use step, set `KORERO_TLS_FINGERPRINT` (pin) or `KORERO_CA_FILE` (private CA); either replaces trust on first use.

### Other measures

- Commands are accepted only from the chat of the channel the bot is in; control commands need the allow-list (or the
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

### Against a local Kōrero server in Docker

`compose.dev.yml` builds the bot from this directory and connects to a server on this machine at
`https://127.0.0.1:8443` with server password `greg`, using host networking (Docker Engine on Linux). The local server's
self-signed certificate is trusted on first use.

```sh
docker compose -f compose.dev.yml up --build
```

The dev bot lets anyone in its channel control it, logs at `debug`, and keeps its identity and the server's remembered
TLS key in the `music-bot-dev-data` volume. Set `KORERO_CHANNEL_ID` to choose the channel. After wiping the server's
data (which also creates a new certificate), run `docker compose -f compose.dev.yml down -v` so the bot registers afresh.

### Checks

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
- With `KORERO_LIVE_DOCKER_IMAGE=<image>` and `--test-name-pattern="first accessible|real YouTube|SIGTERM"` it runs the bot
  from its container image (read-only, no capabilities) against the local server.

Live tests need Bun (for the backend), FFmpeg with libopus, and the backend's dependencies installed.

### CI/CD

- Pull requests run the bot's type check and unit tests. When anything under `bots/music/` changed, they also build
  the image and smoke-test it (yt-dlp, Deno and the native WebRTC module load).
- `.github/workflows/release-music-bot.yml` runs whenever a merge into `main` touches `bots/music/` (and manually). It
  is independent of Kōrero's `v*` releases: tests, native builds on amd64 and arm64 runners, a smoke test of each
  image, then pushes `wardpearce/korero-music-bot:sha-<commit>-<arch>` and publishes the multi-architecture
  `:sha-<commit>` and `:latest` tags. It uses the same `DOCKERHUB_USERNAME` / `DOCKERHUB_TOKEN` secrets
  as the server and landing images.

## Licence

AGPL-3.0-only, like the rest of Kōrero. See [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md) for dependencies and
the programs the bot runs.
