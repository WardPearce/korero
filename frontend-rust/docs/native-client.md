# Native client: networking and voice plan

This plan turns the GPUI UI prototype into a working Korero client. The Bun backend stays as it
is. The UI stays as it is: real state replaces the mock data behind the existing views.

## What the audit found

**GPUI app (`src/`).** `KoreroApp` is a single root entity. It holds navigation state, the
appearance settings and the mock data from `data.rs`. The views (`workspace/*`, `settings.rs`,
`modals.rs`) are `impl KoreroApp` blocks that read `self.channels` and `data::SERVERS`. Channel IDs
are `usize` indexes. Text inputs are static boxes. The only keyboard input is a small key handler
for the theme editor (`TextField`, `active_field`).

**Protocol sources.** The protocol is defined by `docs/protocol.md`, `docs/protocol-v2.schema.json`
(requests, with `additionalProperties: false`), `sdk/src/session.ts` and
`frontend/electron/session.mjs`. The Electron session is the closest model for a native client: it
refreshes tokens before they expire, renews the ticket on the live socket, reconnects with
exponential backoff, and after reconnecting restores presence and rejoins the previous channel.
Some facts this plan relies on:

- `capabilities.heartbeatSeconds` sets the heartbeat interval. Electron clamps it to 5–30 s. The
  idle timeout is 60 s.
- Request IDs start again at 1 on every socket. The 8 s request timeout matches the SDKs.
- After `presence.changed`, `presence.offline`, `channel.member`, `channel.userChanged`,
  `channel.changed` and `state.invalidated`, the TypeScript SDK fetches a new snapshot with
  `state.get` instead of patching its copy. The Rust client does the same.
- The identity challenge uses the server origin (`https://host:port`) as `origin`. The signed
  transcript is `JSON.stringify` of the nine-element array. Private keys use an 83-byte PKCS#8
  envelope, which is base64url-encoded to 111 characters.
- Close codes: 4401 means sign in again (the session was revoked), 4403 means kicked, and 4429
  means a limit was hit. 4401 and 4403 stop reconnection.

**Server trust.** Electron probes the server without verifying its certificate and shows the
SHA-256 of the leaf. After the user approves it, Electron uses that certificate as the only CA and
still checks the hostname and validity period. `docs/server-identity.md` asks clients to pin the
SPKI SHA-256 (`sha256/<base64>`). The server reports the same value as `fingerprint` in
`server/info`, so a user can compare the two.

**Voice (`frontend/src/lib/media/web-voice.ts`).** This is the reference state machine. It keeps
separate generation counters for sending and receiving. `canReceive` is
`!deafened && !adminDeafened && !afk`. `canSend` is
`canReceive && !muted && !adminMuted && canTalk !== false`. When either flag changes, the client
tears down that direction and builds it again. It consumes the producers listed by
`media.producers` plus later `media.producerAvailable` events. It restarts a direction on
`media.transportFailed`, and restarts both on `media.reset`.

**libwebrtc.** libmediasoupclient 3.5.0 targets libwebrtc m140. Its own prebuilt libwebrtc is
published for macOS arm64 only, because their Linux build is disabled. `crow-misia/libwebrtc-bin`
140.7339.x publishes Linux, macOS and Windows builds. Its Linux build uses Chromium's bundled
libc++ (`std::__Cr`), so the C++ side has to be compiled with clang against those headers.

**Media build (Phase 5).** `scripts/fetch-media-deps.sh` downloads the pinned dependencies into
`third_party/media` (gitignored): libwebrtc-bin 140.7339.2.0 (checked by SHA-256),
libmediasoupclient 3.5.0, libsdptransform 1.2.10, and the libc++/libc++abi headers at the
revisions WebRTC M140 pins. The prebuilt ships only libc++'s `.h` files, which is why the headers
are fetched separately. Chromium's `__config_site` and `__assertion_handler` are vendored in
`crates/korero-media/cxx/libcxx`. `.cargo/config.toml` sets `CXX` to `tools/clang++`, which
compiles all of the workspace's C++ against that libc++ (cxx's runtime included) with Chromium's
defines. `libwebrtc.a` provides libc++ and libc++abi at link time, and `link-cplusplus` is set to
link nothing, so libstdc++ never enters the binary.

The prebuilt has three gaps, filled in `cxx/webrtc_missing.cc`:
- Its patched headers declare `RtpStreamConfig::Rtx::Rtx()` and `LossBasedBweV2::Config::Config()`
  but the archive doesn't define them. Both are defaulted.
- `api/field_trials.cc` is missing. Only libmediasoupclient's fallback factory uses it, and the
  engine always supplies its own, so `FieldTrials::Create` aborts if it is ever called.

libmediasoupclient copies WebRTC's `networkPriority` into the encodings it sends with
`media.producer.create`. The server's schema rejects unknown fields (mediasoup-client in the
browser doesn't send it), so the engine keeps only mediasoup's encoding fields.

## Architecture

```text
frontend-rust/            (Cargo workspace root, binary crate korero-gpui)
  src/state/              live view model, GPUI glue (no protocol code)
  crates/korero-client/   GPUI-free SDK: TLS trust, identity, HTTP, WebSocket session, protocol types
  crates/korero-voice/    GPUI-free port of WebVoice: rooms per (socket, channel), send/receive sides
  crates/korero-media/    cxx bridge + C++ engine around libmediasoupclient: one Device, one send
                          and one receive transport, platform or synthetic audio device
```

- **Runtime.** A shared multi-threaded tokio runtime runs all networking. GPUI receives
  `SessionEvent`s through a channel, polled by a task started with `cx.spawn`, and applies them
  with `entity.update`. Commands go the other way: `SessionHandle` methods return futures that run
  on tokio, and GPUI tasks await their `JoinHandle`.
- **Session actor.** One task per server owns the socket, credentials, heartbeat and reconnection.
  Each socket gets a new generation number. Work started for an older generation is discarded.
  The actor publishes an immutable `SessionView` (phase, snapshot, error) after every change.
- **TLS.** Every server gets a rustls `ClientConfig`, shared by reqwest and tokio-tungstenite. It
  trusts either the platform roots or a pinned SPKI. The pinned verifier checks the digest, the
  validity period, the SAN and the handshake signature, using the approved leaf as the trust
  anchor.
- **Storage.** The identity private key and refresh tokens are kept in the OS keyring (`keyring`
  crate, Secret Service on Linux). Saved servers (origin, server ID, SPKI pin, name) are kept in a
  JSON file next to the appearance settings. Access tokens and tickets stay in memory.
- **Voice manager (Rust).** A port of `WebVoice`. It owns the transports, the producer and the
  consumers through opaque handles from `korero-media`, and it drives them from snapshots and
  `media.*` events.

## Phases and status

| Phase | Scope | Status |
| --- | --- | --- |
| 1 | Audit and plan | done |
| 2 | `korero-client`: types, TLS, identity, HTTP, session actor, tests against a real Bun server | done |
| 3 | Auth flows and persistence: connect, trust, login, register, bootstrap, saved servers | done |
| 4 | GPUI integration: rail, channel tree, members, join/leave, presence, connection states | done (signalling only, no audio) |
| 5 | libwebrtc + libmediasoupclient build, cxx bridge, standalone mic/playback proof | done (Linux x64) |
| 6 | Rust voice manager (send/receive, permissions, recovery) | done |
| 7 | Voice in GPUI (toolbar, speaking, device selection) | done: devices, levels, input modes, preview meter, talk shortcut and per-person volume |
| 8 | Reliability, shutdown, README | done: voice closes before exit, README covers the media build |

## Testing

- Unit tests for the identity transcript bytes, base64url, PKCS#8 parsing and import/export, using
  vectors produced by the TypeScript implementation.
- Integration tests (`cargo test -p korero-client -- --ignored`) start a real backend with
  `bun backend/src/index.ts` in a temporary data directory, read the setup token from stdout, pin
  the generated certificate, and exercise bootstrap, register, login, refresh, tickets, the
  WebSocket, join/leave, presence and reconnection.
- `cargo test -p korero-media --test backend -- --ignored` sends a synthetic 440 Hz tone from one
  client through a real backend to another and checks the server's transport stats, the
  receiver's inbound RTP and the decoded playback level, then gates the microphone and checks
  for silence. `cargo run -p korero-media --example devices` lists the platform's audio devices.
- `cargo test -p korero-voice --test backend -- --ignored` runs two voice managers on synthetic
  audio through a real backend: join, mute and unmute (new producer picked up from the event),
  deafen and undeafen (sources listed again with `media.producers`), a server restart with
  automatic recovery, and leaving. Each step checks the reported mode and whether audio is heard.
- `src/state` has unit tests for turning a snapshot into the channel tree and member rows.
- The GPUI client was checked by hand against a local backend (X11, driven with `xdotool`): local
  identity creation, connect, certificate approval, owner bootstrap with the setup token, the
  channel tree, joining and leaving voice, mute and deafen round-tripping through the server,
  reconnecting after the server restarts (channel, mute and deafen restored), resuming the saved
  session on relaunch, and a clean exit.
- Voice in the GPUI client was checked off-screen: two instances on an Xvfb display (lavapipe
  Vulkan, `KORERO_GPUI_AUDIO=synthetic`) against a local backend. Both joined the Lobby and
  showed "Transmitting" with their own speaking ring. The other member's ring follows the
  server's `channel.voiceActivity`. Muting one client cleared its ring on the other and showed the
  muted icon there. Leaving updated both. Every synthetic client plays the same steady tone, so
  once a client hears another one, its echo canceller and noise suppression remove its own tone
  and it stops transmitting. Turn both off in Audio settings for two-client tests; the change
  applies to the running call.
- Audio settings were checked the same way: device lists from the synthetic backend, the
  microphone preview and meter, the voice activity threshold closing above the live level,
  push-to-talk and toggle-to-talk with the talk shortcut, capturing a new shortcut, settings
  surviving a relaunch, and per-person volume saved from the member dialog. The preview gates the
  raw microphone, while a call gates after echo cancellation and noise suppression (as the web
  client gates after the browser's processing), so the two can read differently.
