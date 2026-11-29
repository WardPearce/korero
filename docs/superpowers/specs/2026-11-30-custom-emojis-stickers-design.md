# Custom emojis and stickers

## Intent

A Korero server gets its own library of custom emojis and stickers. Any member can use
them. Only roles that hold a new permission can add, rename or delete them. Animated GIFs
work for both. Each image has a maximum size, and the library has its own storage budget
that shows up next to the other storage budgets.

## Goals

- Each custom emoji and sticker is identified by a server-generated UUID. Names are labels
  and can be renamed without breaking old messages.
- Custom emojis work inline in channel messages, direct messages and reactions.
- A sticker is sent as a message on its own and shows larger than an emoji.
- PNG, GIF (animated or still) and WebP are accepted for both.
- Limits apply to each image's size and dimensions and to the library's total bytes, and
  operators can configure them.
- The new `manageEmojis` permission controls adding, renaming and deleting. Administrators
  and Owners get it by default.

## Non-goals

- Lottie or APNG-specific handling. APNG passes as PNG if it validates, but nothing more.
- Sticker packs, per-channel or per-role emoji restrictions, and emoji usage statistics.
- Cross-server emojis.
- Server-side transcoding or resizing. The server validates images and the client scales
  them.

## Anti-goals

- Uploads letting a client store unbounded data, or bypassing the budget through renames or
  races.
- A served image running script. No SVG is accepted, and the MIME type always comes from
  the bytes.
- Deleting an emoji breaking how old messages render.
- Custom emojis disappearing when message retention expires or when persistence is off.

## Approaches considered

- **A. Database blobs referenced by UUID (chosen).** This follows the existing
  `profile_pictures` and `attachments` pattern. Backups stay a single SQLite file.
- B. Files in the storage directory. This keeps blobs out of SQLite, but nothing else
  stores data on disk this way, and it adds cleanup and backup complexity.
- C. Stickers as regular attachments. Attachments expire with their message, count against
  the attachment budget and need persistence, which conflicts with a permanent library.

## Decisions

### Limits (Discord-aligned defaults)

| Kind    | Max bytes | Max side | Formats        |
|---------|-----------|----------|----------------|
| Emoji   | 256 KiB   | 128 px   | PNG, GIF, WebP |
| Sticker | 512 KiB   | 320 px   | PNG, GIF, WebP |

The size and side limits are maximums. Smaller and non-square images are fine.

New `[limits]` settings:

- `custom_emoji_bytes`, default 262144, valid 16384–1048576.
- `custom_sticker_bytes`, default 524288, valid 16384–4194304.
- `stored_custom_emoji_bytes`, default 67108864 (64 MiB), valid 1048576–1099511627776.
  This one budget covers emojis and stickers together and applies whether or not
  persistence is on.
- `custom_emoji_count`, default 500, valid 1–10000. This caps emojis and stickers
  combined, so lists stay bounded.

Side limits are protocol constants, not config: 128 for emojis, 320 for stickers. The
largest upload must still fit the WebSocket limit, or the upload goes over HTTP (see below).

### Data model

New table `custom_emojis`:

- `id`: UUID, primary key.
- `kind`: `"emoji"` or `"sticker"`.
- `name`: 2–32 characters of `[a-z0-9_]`, unique per kind (case-folded).
- `mime`
- `size`
- `width`
- `height`
- `animated`: boolean.
- `data`: blob.
- `createdBy`: references `accounts`, set to null when the account is deleted. The image
  stays.
- `createdAt`

Usage is computed with `SUM(size)` inside the write transaction, as attachments do today.
The insert runs in an `immediate` transaction that checks the count and byte budget, so
concurrent uploads can't overshoot. An SQL migration in `backend/src/database/migrations`
adds the table and inserts the `manageEmojis` permission row, and grants it to
Administrator and Owner.

### Validation

The server parses the image header and refuses anything it can't verify:

- **PNG:** signature, IHDR dimensions and chunk CRCs, reusing the profile-picture checker
  generalised. `acTL` marks it animated.
- **GIF:** `GIF87a`/`GIF89a`, logical screen dimensions, and more than one image
  descriptor marks it animated.
- **WebP:** RIFF/WEBP, with VP8, VP8L or VP8X dimensions. The VP8X animation flag marks it
  animated.

The MIME type is derived from the bytes, never taken from the client. Images over the size
or dimension limit fail with `INVALID_REQUEST` and a clear message. Budget or count
overflow fails with `LIMIT`.

### API

Uploads use HTTP, like profile pictures, because the bodies are larger than typical
WebSocket frames:

- `POST /api/v1/emojis` with `{ kind, name, data: base64 }`. Needs `manageEmojis`, is
  rate-limited per account and returns the emoji metadata.
- `GET /api/v1/emojis/:id` returns `{ mime, data: base64 }` as JSON, matching how profile
  pictures load with a bearer token. Any signed-in account can call it. The response has
  `Cache-Control: private, max-age=31536000, immutable`. That caching is safe because the
  ID never points to different bytes. Clients cache the image by ID with no expiry.

The realtime requests are:

- `emoji.list`: any member. Returns metadata only.
- `emoji.rename`: `{ id, name }`, needs `manageEmojis`.
- `emoji.delete`: `{ id }`, needs `manageEmojis`.

Each change broadcasts an `emoji.updated` or `emoji.deleted` event to connected peers. The
connect snapshot includes the metadata list, so clients don't need a separate fetch.
Uploads, renames and deletes are audit-logged. A capability flag `customEmojis: true` is
added to the server info, along with the limit values.

### Messages and reactions

- **Inline emoji:** the rich HTML carries `<span data-emoji="<uuid>">:name:</span>`. The
  server sanitizer allows the `data-emoji` attribute on `span` when its value is a UUID, and
  the client's DOMPurify allowlist is updated to match. The plain `text` field keeps
  `:name:`, so search and plain-text clients still read sensibly. Clients render the span
  as an `<img>` loaded from `/api/v1/emojis/:id`. When the UUID is unknown because the
  emoji was deleted, the `:name:` text shows instead.
- **Reactions:** `message.react` `emoji` accepts either Unicode (as now) or
  `custom:<uuid>`, and the latter must be an existing emoji of kind `emoji`. Existing
  reactions keep their stored string after a delete and render as a placeholder.
- **Stickers:** `message.send` gains an optional `stickerId`. A sticker message has empty
  text and no attachment, and the sticker must exist and be of kind `sticker`. A new
  nullable `sticker_id` column on `messages` stores it, with no foreign key, so messages
  outlive a deleted sticker and show a "Sticker deleted" placeholder. Stickers need the
  `text` permission, not `attachFiles`.
- **Direct messages:** the same span and sticker reference travel inside the encrypted
  payload. The client fetches the image from the server, which can then see that this
  account loaded that emoji. This is noted in `docs/protocol.md`.

### Frontend

- Emoji picker (`EmojiPicker.svelte`): register the server's emojis through
  `emoji-picker-element`'s `customEmoji` support under a "Server" category. Picking one
  inserts the emoji span in the composer, or sends `custom:<uuid>` as a reaction.
- The composer turns typed `:name:` into the span when an exact server emoji match exists.
- A sticker button next to the emoji button opens a grid of stickers. Picking one sends it
  immediately.
- `RichMessage` renders emoji spans at line height, shown larger when the message is only
  emojis. Sticker messages render at up to 160 px, and clicking opens `MediaViewer`.
- Server administration gets an "Emojis & stickers" section. It is visible to holders of
  `manageEmojis` and offers upload (kind, name, file), rename, delete and a usage meter
  against the budget. `ServerMetrics` storage adds a "Custom emojis" row.
- i18n strings go in `en.json`. Animated images always animate. There is no app
  reduced-motion preference, and pausing GIFs needs canvas work that is out of scope.

### SDK and docs

- Add the types, requests, events and capability to `sdk/src`, then reinstall the SDK in
  the frontend.
- Update `docs/protocol.md`, `protocol-v1.schema.json` and `server.example.toml`.

## Left to the builder

- Exact UI layout and copy for the admin section and the sticker picker.
- Whether autocomplete for `:name:` in the composer is a popup or replace-on-type.
- The upload rate limit, with a suggested default of 30 per account per minute.
- Test split. At minimum: unit tests for the image validators, and integration tests for
  permission, budget, count, rename, delete, react with `custom:`, and stickers in
  messages.
