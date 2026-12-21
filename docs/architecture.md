# Architecture

The server is one Bun process with a small pool of mediasoup C++ worker subprocesses.
Elysia owns HTTP and WebSocket I/O, validation and connection limits. Modules own
authentication, channels, presence and media independently of HTTP routing. One
process owns each data directory and the active connection map.

| Path | Responsibility |
| --- | --- |
| `src/config` | TOML defaults, environment overrides, networking validation |
| `src/database` | Drizzle schema, applied migration history, SQLite lifecycle and backups |
| `src/security` | Credential verifier key, generated TLS identity, filesystem integrity and rate limits |
| `src/app.ts` | Composes the Elysia app from the request guards and route groups |
| `src/http/guards.ts` | Per-request proxy and origin checks, CORS, body size limits and error responses |
| `src/http/routes/` | One Elysia plugin per route group: server, auth, account, hosted accounts, chat, attachments, emojis, channels, admin, WebSocket |
| `src/modules/auth/` | Accounts, device identities, sessions, WebSocket tickets, setup, server password and invitations |
| `src/realtime/index.ts` | WebSocket lifecycle: authentication, ordered requests, retries, keepalive and the periodic sweep |
| `src/realtime/hub.ts` | Shared realtime state: connections, voice membership, chat readers and access rechecks |
| `src/realtime/permissions.ts` | Roles, grants, channel overrides, the rank hierarchy and every permission decision |
| `src/realtime/requests.ts` | Routes each WebSocket request type to its service |
| `src/realtime/services/`, `src/realtime/chat/` | Channels, roles, moderation, administration, direct messages, emojis, media requests and channel chat |
| `src/modules/media.ts` | Worker pool, router lifecycle, WebRTC resources and speech activity |
| `src/modules/link-previews/` | Safe fetching and parsing of link and X post previews |
| `src/protocol` | Language-independent input schemas shared by the transports |
| `src/cli.ts` | Command line, first startup, operation and shutdown |
| `scripts`, `tests` | Native build, packaging and repeatable verification |

## Startup and storage

Configuration is checked before opening listeners. The process creates and locks the
data directory, applies checked-in Drizzle migrations, seeds roles and Lobby, and loads
the verifier key and TLS identity. Then it starts media workers and binds the
signalling endpoint. Shutdown closes WebSockets and peer media, reaps workers,
closes SQLite and releases the file lock.

Drizzle's Bun SQLite driver uses a single synchronous local connection with foreign keys
and WAL. Critical writes use immediate transactions, including setup token consumption,
invitation usage, credential rotation, and ban plus device revocation. Application SQL
is generated from Drizzle models. The database adapter handles SQLite connection flags,
the exclusive instance lock, and the backup snapshot. SQL migration files are generated
by Drizzle Kit and embedded into the standalone binary with their journal.

## Connection and media lifecycle

The ticket handshake binds a single socket to a device session. Online presence groups
connections by account. Channel maps contain connection IDs, so the same account can
join distinct channels from multiple devices. Each connection has at most one current
channel. Reconnection creates a new connection and fetches an authoritative snapshot.
Cached request replies are socket-local and bounded.

One server owns both accounts in a direct conversation. It resolves the
recipient’s public identity, accepts encrypted packets and delivers them to each
participant’s active device sessions, independent of channel membership. When no
recipient device is connected, SQLite queues the packet until a recipient device
fetches and acknowledges it, or until the offline delivery cutoff. With message
persistence enabled, SQLite also keeps delivered packets until the retention
cutoff. Clients fetch pending packets, inbox and history after reconnecting.

Each worker has a shared UDP/TCP WebRtcServer. The first media request in an occupied
channel creates its Opus router and audio-level observer on the least loaded available
worker. Peers use separate send and receive transports. Consumers start paused and
resume on a distinct request. Resource ownership plus channel authorization is checked
before and after asynchronous negotiation. A membership generation changes on each
leave or move, so late completions cannot attach resources to a replacement membership.

Leaving a channel closes all transports belonging to that membership. The final
departure releases the router and observer, and removes ephemeral channels.
Revocation closes all associated WebSockets and transports. A failed worker's rooms
are discarded, clients receive `media.reset`, and the server attempts a restart.
Producers are dropped when the user loses speaking permission or is muted. The SFU
uses the RTP audio-level header extension for speaking events. [RFC 6464](https://www.rfc-editor.org/rfc/rfc6464.html)

## Trust boundaries

TLS secures signalling and device credentials. ICE and DTLS-SRTP establish an
independent client-to-SFU media hop. The SFU enforces producer and consumer access
and forwards encoded streams. In channels with `e2ee: false`, the SFU has access
to the encoded media.

In channels with `e2ee: true`, a client worker encrypts the encoded microphone,
screen-share audio and video, and camera frames before they reach the SFU. The
server relays encrypted sender keys among current voice connections. Clients
rotate sender keys as membership changes. The server can still see the roster,
traffic timing, codec headers and RTP audio levels. Channel chat and activity
state use server-readable signalling and storage. Whispers to ordinary channels
use that destination's media protection.

Clients remember the first identity key they see for an account on a server.
That initial key comes from the server. Comparing safety codes in person or
over a trusted channel verifies the identity independently, using the same
local verification as direct messages. A changed or conflicting key blocks media
key exchange with the affected account. An unverified account can participate on
the strength of its first-seen key. [Voice encryption design](superpowers/specs/2026-12-21-voice-e2ee-design.md)
