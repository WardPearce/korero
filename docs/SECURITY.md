# Security

This page explains how the server and the clients protect accounts, messages and
media, and what each side trusts. The linked pages give protocol-level detail.

## Reporting a vulnerability

Report vulnerabilities privately through GitHub's **Report a vulnerability** button
on the repository's Security tab. Don't open a public issue. Include the affected
version, the steps to reproduce the problem and its impact.

## Threat model

| Party | Can see | Cannot see |
| --- | --- | --- |
| Voice server operator | Account public keys, display names, channel chat, channel attachments, link preview requests, media in ordinary channels, and call metadata including membership and audio levels | Verified direct message contents, encrypted call contents when all recipient identities are verified, identity private keys, hosted account passwords |
| Hosted account provider | Usernames, credential verifiers, encrypted profile size and revision | The password, the private key, bookmarks, saved server passwords, appearance settings |
| Network attacker | Addresses and traffic volume | Signalling, credentials and media, provided the client verifies the server certificate |
| Another member | What their roles and channel permissions allow | Other members' direct messages and credentials |

Channel chat is server-readable. In an end-to-end encrypted voice channel,
clients encrypt the media payload before the SFU receives it. Each participant
who receives the keys can hear or view that media. Servers supply participant
identities on first use, so compare every participant’s safety code in person
or over a trusted channel when you need protection from the server operator.
[Architecture](architecture.md#trust-boundaries)

## Backend

The server is one Bun process that runs Elysia for HTTPS and WebSockets, and a pool
of mediasoup worker subprocesses for media. See [Architecture](architecture.md).

### Transport and server identity

All signalling uses TLS. The server generates a self-signed ECDSA P-256 certificate,
loads a manually configured certificate, or runs behind an explicitly configured
reverse proxy. Clients identify a server by the SHA-256 hash of its certificate's
public key and pin that value after the user approves it. ICE and DTLS-SRTP protect
media between each client and the SFU. See [Server identity](server-identity.md)
and [Deployment](deployment.md).

### Accounts and sessions

A voice server account is an Ed25519 public key. To sign in, the client signs a
single-use challenge bound to the server, origin, operation, public key and device
name. The challenge expires after 60 seconds. The server never receives the private key.

Each sign-in creates a device session with a 15-minute access token and a refresh
token that expires after 90 days without use. The server stores only
domain-separated HMAC-SHA-256 verifiers of these tokens, keyed by
`secrets/credentials.key`, and compares them in constant time. Refreshing replaces
both tokens. Replaying an old refresh token after the short retry window revokes the
whole session and closes its sockets. A WebSocket authenticates with a single-use
ticket from an authenticated HTTP request, so bearer tokens never appear in a URL.

The optional shared server password is stored as an Argon2id hash. When
`server.password` is set in the TOML, the server also keeps an Argon2id hash of the
last value it applied, so a password changed in the app survives restarts until the
TOML value changes. Password hashing
runs in a bounded queue, with at most one job per client, so sign-in floods cannot
use up the CPU. Registration can be open, invitation-only, admin-invitation-only or
disabled. The first Owner claims the server with a 15-minute setup token printed
locally. After that, only the host's CLI can issue a setup token, to recover Owner access.
Redeeming it removes Owner from every other account and revokes their sessions, so a lost
device cannot keep Owner access. While such a token is outstanding, public server info
reports `ownerRecovery: true`. See [Authentication](authentication.md).

### Authorization

The realtime module checks role and channel permissions on every request, not only
when the client shows a control. Media requests check resource ownership and channel
access before and after asynchronous WebRTC negotiation. Each membership has a
generation number, so a negotiation that finishes after the member leaves or moves
cannot attach to the new membership. Bans revoke device sessions in the same
transaction. Revoking a session closes its sockets and media transports.

### Untrusted input

- Elysia validates every HTTP body and WebSocket message against the schemas in
  `src/protocol` before a module sees it.
- Rich chat markup passes through a server-side allowlist (`src/security/html.ts`)
  before it is stored or relayed. It keeps a fixed set of formatting tags, `http` and
  `https` links, and mention and emoji attributes. Clients sanitize again when they render.
- Uploaded images, such as profile pictures, custom emojis and stickers, must parse
  as PNG, GIF or WebP, with checksums and dimensions checked (`src/security/images.ts`).
  The declared type is ignored.
- Link preview pages and images are fetched by the server to keep the reader's
  address from their hosts.
  The server connects only to publicly routable addresses and checks every resolved
  address, including after each redirect. It connects to the exact address it
  checked, so a changing DNS answer can't redirect the request to a private network.
  It follows at most three redirects and stops after five seconds. It reads up to
  512 KiB for a page and 4 MiB for an image. It recognises PNG, JPEG, GIF, WebP and
  AVIF by their bytes.

### Limits

Per-IP, per-account and server-wide token buckets limit sign-in, WebSocket
requests, media operations, channel joins, messages, attachments, link previews and
pokes. Pending WebSocket connections, connections per account, stored messages,
attachments and hosted profiles all have caps. Behind a proxy, the server trusts
forwarded addresses only from `server.trusted_proxies`. IPv6 clients are limited per
/64. The defaults and their settings are listed in [Deployment](deployment.md).

### Data at rest

The data directory must be owned by the server user and must not be writable by
anyone else. The server refuses to start otherwise. Secrets such as the credential
key and TLS private key are written atomically with owner-only permissions. An
exclusive lock stops two processes from sharing one data directory. The mediasoup
worker binary is checked against its expected SHA-256 digest before it runs.

SQLite holds account public keys, session verifiers, channel chat, attachments and,
depending on configuration, encrypted direct message packets. Channel chat is stored
as plaintext. Backups contain `secrets/credentials.key` and the TLS private key, so
encrypt them and store them securely.

## Clients

The SvelteKit client runs in a browser, in Electron on the desktop and in Capacitor
on mobile. The [TypeScript SDK](../sdk/) provides the identity, direct-message
cryptography and session code that all three share. See
[Client architecture](frontend-architecture.md).

### Identity and keys

The client generates the Ed25519 identity key on the device. With a local
identity, the private key, saved servers and saved server passwords are stored in
the app's IndexedDB storage without additional encryption. They rely on the
device's own storage protection. An identity export is encrypted with a passphrase.

With a hosted account, the client derives keys from the password with Argon2id and
HKDF. It encrypts the private key, bookmarks, saved server passwords and appearance
settings with AES-256-GCM before uploading them. The provider stores only the
ciphertext and a verifier for the derived sign-in credential. Device links and
recovery codes are described in [Authentication](authentication.md).

### Direct messages

Direct messages are end-to-end encrypted between two accounts on the same server.
The client derives an X25519 shared secret from the two Ed25519 identities and
encrypts each message with AES-256-GCM, under a key derived for that message ID.
The sender signs every packet with Ed25519. Before sending or reading messages, both
people compare a safety code over a trusted channel. The client then pins that code
and refuses a changed key. Packets that fail verification are shown as errors and
never stored.

The server can see who messages whom, when and how large each message is. It can
also see which custom emojis a message displays and, when someone requests a
preview, which links it contains. Decrypted messages are archived in plaintext in
the device's IndexedDB storage. See [Protocol](protocol.md#encrypted-direct-messages).

### Rendering untrusted content

Chat markup is sanitized with DOMPurify against the same allowlist the server
uses, and links must be `http` or `https`. The build sets a content security policy
that allows scripts only from the app itself, blocks plugins and `<base>`
overrides, and allows only the `youtube-nocookie.com` player as a frame. Link preview
images, including YouTube thumbnails, come through the server. Video previews
contact their hosts when the reader presses play. Turning off **Preview media
automatically** stops previews from loading until requested.

### Electron

The renderer runs sandboxed, with context isolation and without Node.js. It is
served from a privileged `korero://` scheme. The main process:

- blocks navigation away from the app and sends `http`, `https` and `mailto` links
  to the system browser;
- grants microphone, camera, screen capture, notification and clipboard permissions
  only to the app's main frame;
- accepts IPC commands only from the main window's top frame on the app origin;
- relays HTTPS and WebSocket traffic for the renderer, only to servers whose
  certificate was approved, and verifies those connections itself. For a private
  server, the app shows the certificate digest for approval and requires a new
  approval when the certificate changes.

The renderer runs the SDK session, as the web client does, so it holds the access
and refresh tokens in memory and signs identity challenges.

### Mobile

Capacitor uses the platform's HTTPS trust store. A private server needs a
certificate that the device trusts, or an HTTPS reverse proxy with a trusted
certificate. The app doesn't pin self-signed certificates on mobile.

## Operator checklist

- Keep the data directory and backups private. They contain the credential key and
  TLS private key.
- Publish the server fingerprint through a channel your members already trust,
  or use a publicly trusted certificate.
- Keep registration on `invitation` or `admin` unless the server is meant to be public.
- Set `server.trusted_proxies` to exact addresses when running behind a proxy.
- Turn off `messaging.link_previews` or `messaging.x_post_previews` if the server
  shouldn't make outbound requests to sites linked in chat.
- Rotate the TLS key with `identity rotate` if it may have leaked. Every client then
  approves the new key.
