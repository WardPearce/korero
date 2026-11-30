# Custom Emojis and Stickers Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add a server-wide library of custom emojis and stickers. Each one has a UUID and
can be a PNG, GIF or WebP, animated or not. The library has size limits and its own storage
budget. Anyone can use it, but only roles with `manageEmojis` can change it.

**Architecture:** Images are blobs in a new `custom_emojis` SQLite table, owned by a new
`CustomEmojis` module. `realtime.ts` calls into it for list, rename and delete, for
validating reactions and stickers, and for the connect snapshot. Uploads and downloads go
over HTTP in `app.ts`, as profile pictures do. Messages refer to emojis by UUID:
`<span data-emoji>` in rich HTML, `custom:<uuid>` in reactions, and `stickerId` on
messages. The frontend keeps an in-memory cache of images keyed by ID, and that cache never
needs invalidating because an ID always points to the same bytes.

**Tech Stack:** Bun, Elysia, Drizzle (SQLite), SvelteKit with Svelte 5, emoji-picker-element,
and the `sdk/` TypeScript client.

**Spec:** `docs/superpowers/specs/2026-11-30-custom-emojis-stickers-design.md`

## Global Constraints

- Emoji max 256 KiB and 128 px per side. Sticker max 512 KiB and 320 px per side. These are
  maximums, not exact sizes.
- Formats are PNG, GIF and WebP only. The MIME type comes from the bytes, never from the
  client. SVG is never accepted.
- Config (`[limits]`):
  - `custom_emoji_bytes`: default 262144, valid 16384–1048576.
  - `custom_sticker_bytes`: default 524288, valid 16384–4194304.
  - `stored_custom_emoji_bytes`: default 67108864, valid 1048576–1099511627776.
  - `custom_emoji_count`: default 500, valid 1–10000.
  - `custom_emoji_uploads_per_minute`: default 30, valid 1–1000.
- Side limits are protocol constants: `customEmojiMaxSide = 128` and
  `customStickerMaxSide = 320`.
- Names match `^[a-z0-9_]{2,32}$` and are unique per kind.
- The `manageEmojis` permission is granted to Administrator and Owner by default and isn't
  a channel permission.
- The budget and count apply whether or not `messaging.persistence` is on.
- Error codes: wrong format, size or dimensions → `INVALID_REQUEST`; budget or count full →
  `LIMIT`; duplicate name → `CONFLICT`; unknown ID → `NOT_FOUND`; no permission →
  `FORBIDDEN`.
- Any task that touches `sdk/src` ends by running `bun install` in `frontend/`. Before
  running `test:e2e:frontend`, rebuild the frontend.

## Review Focus

1. **Two names differing only in case, such as `Party` and `party`.** Names are lowercase
   only, so `Party` gets `INVALID_REQUEST` and a second `party` of the same kind gets
   `CONFLICT`. Pinned in Task 3.
2. **A disguised or truncated file**, such as HTML or SVG bytes, or a truncated GIF or WebP
   header. Rejected with `INVALID_REQUEST` and never a crash. Pinned in Task 1.
3. **An upload that lands exactly on the budget.** It succeeds, and the next upload of any
   size fails with `LIMIT`. Pinned in Task 3.
4. **A kind mismatch:** a sticker ID used as a reaction, or an emoji ID used as a sticker.
   Both get `INVALID_REQUEST`. Pinned in Task 4.
5. **Deleting an emoji or sticker still used in history.** History still loads: the message
   keeps its `stickerId` and the reaction keeps its string, and clients render a fallback.
   Pinned in Task 4 on the server and Task 6 on the client.

---

### Task 1: Image inspector

**Files:**
- Create: `backend/src/security/images.ts`
- Test: `backend/tests/unit/images.test.ts`

**Interfaces:**
- Produces: `export type ImageInfo = { mime: "image/png" | "image/gif" | "image/webp"; width: number; height: number; animated: boolean }`
  and `export function inspectImage(bytes: Buffer): ImageInfo | null`.
  It returns null for anything it can't fully verify.

- [ ] **Step 1: Write failing tests** with fixtures built in the test using small helpers.
  Build PNGs with real CRCs via `Bun.hash.crc32`, GIFs as header plus descriptors, and WebPs
  as RIFF chunks.
  - `png still`: 16×16 → `{ mime: "image/png", width: 16, height: 16, animated: false }`
  - `png animated`: an `acTL` chunk before IDAT → `animated: true`
  - `png bad crc` → `null`
  - `gif still`: `GIF89a`, 32×20, one `0x2C` descriptor → `{ mime: "image/gif", width: 32, height: 20, animated: false }`
  - `gif animated`: two descriptors → `animated: true`
  - `gif truncated`: only the first 8 bytes → `null`
  - `webp VP8L`: 300×200 → `{ mime: "image/webp", width: 300, height: 200, animated: false }`
  - `webp VP8X animated`: flag bit `0x02` set, canvas 64×64 → `animated: true`
  - `webp RIFF size mismatch` → `null`
  - `svg/html bytes` (`<svg …>` and `<!doctype html>`) → `null`
  - `zero width` → `null`
- [ ] **Step 2:** Run `cd backend && bun test tests/unit/images.test.ts`. Expect FAIL,
  because the module doesn't exist yet.
- [ ] **Step 3: Implement `inspectImage` in `backend/src/security/images.ts`.**
  - **PNG:** use the same chunk walk with CRC checks as `decodeProfilePicture` in
    `backend/src/modules/auth.ts:39`. Copy the walk rather than refactor auth. Require IHDR
    first and IEND last, and set `animated` when `acTL` is present.
  - **GIF:** skip the global colour table, then walk the blocks. `0x21` starts an extension
    and its sub-blocks are skipped; `0x2C` is an image descriptor, followed by an optional
    local table and LZW sub-blocks; `0x3B` is the trailer. Count descriptors and return null
    on any overrun.
  - **WebP:** the RIFF length must equal `bytes.length - 8`. Read dimensions from the
    `VP8 `, `VP8L` or `VP8X` header. For `VP8X`, take the canvas size and the animation
    flag.
- [ ] **Step 4:** Run the same command and expect PASS.
- [ ] **Step 5:** Commit: `git commit -m "Add PNG, GIF and WebP image inspector"`.

### Task 2: Schema, migration, permission and config

**Files:**
- Modify: `backend/src/database/schema.ts`. Add a `customEmojis` table and add
  `stickerId: text("sticker_id")` to `messages`.
- Modify: `backend/src/database/index.ts:32-43`. Append `"manageEmojis"` to `permissions`.
  Administrator and Owner already receive every permission.
- Create: `backend/src/database/migrations/0028_custom_emojis.sql`, plus meta and journal,
  using `bun run db:generate`.
- Modify: `backend/src/config/index.ts`. Add the five `[limits]` keys from Global
  Constraints with their ranges and defaults.
- Modify: `backend/src/protocol/index.ts`. Export `customEmojiMaxSide = 128`,
  `customStickerMaxSide = 320`, `customEmojiName = /^[a-z0-9_]{2,32}$/`, and
  `customReaction = /^custom:[0-9a-f-]{36}$/`.
- Modify: `backend/server.example.toml`. Document the five keys in `[limits]`.
- Test: `backend/tests/integration/persistence.test.ts`. Add a test there.

**Interfaces:**
- Produces: `customEmojis` with these columns:
  - `id` text PK
  - `kind` text enum `["emoji","sticker"]`
  - `name` text
  - `mime` text
  - `size` int
  - `width` int
  - `height` int
  - `animated` boolean
  - `data` blob
  - `createdBy` text nullable, FK to `accounts.id` with `onDelete: "set null"`
  - `createdAt` int
  - Indexes: unique index `custom_emojis_name` on `(kind, name)`.
- Produces: `messages.stickerId` (nullable, no FK). `Permission` includes `"manageEmojis"`.

- [ ] **Step 1: Write failing test** `upgraded servers grant manageEmojis to Administrator and Owner`.
  Bootstrap an owner, connect, and assert that `state.serverPermissions` contains
  `"manageEmojis"`. Register a Member and assert theirs doesn't.
- [ ] **Step 2:** Run `cd backend && bun test tests/integration/persistence.test.ts` and
  expect FAIL.
- [ ] **Step 3:** Edit the schema, permissions, config and protocol constants, then run
  `bun run db:generate`.
- [ ] **Step 4:** Edit the generated SQL so it does all of the following, and nothing more:
  - creates `custom_emojis`
  - adds the `sticker_id` column
  - `INSERT OR IGNORE INTO permissions(name) VALUES ('manageEmojis')`
  - `INSERT OR IGNORE INTO role_permissions(role, permission) SELECT name, 'manageEmojis' FROM roles WHERE name IN ('Administrator','Owner')`

  The insert at `database/index.ts:88` only seeds fresh databases, so this migration
  covers upgraded ones.
- [ ] **Step 5:** Run the test and `bun run check`, and expect PASS.
- [ ] **Step 6:** Commit: `git commit -m "Add custom emoji schema, permission and limits"`.

### Task 3: Library management (upload, download, list, rename, delete, budget)

**Files:**
- Create: `backend/src/modules/custom-emojis.ts`
- Modify: `backend/src/app.ts`.
  - Add `POST /api/v1/emojis` and `GET /api/v1/emojis/:id`.
  - Exempt the POST path from the generic body-size gate the same way
    `attachmentPath` and `picturePath` are at lines 181–189, and read the body with
    `readBoundedJson` and a limit of
    `attachmentDataLength(config.limits.custom_sticker_bytes) + 256`.
  - Add a per-account `RateLimit(config.limits.custom_emoji_uploads_per_minute)` for
    uploads and `RateLimit(600)` for downloads.
  - Add `customEmojis: true` and
    `customEmojiLimits: { emojiBytes, stickerBytes, emojiSide: 128, stickerSide: 320 }`
    to capabilities at line 224.
- Modify: `backend/src/protocol/index.ts`.
  - `httpBodies.customEmojiUpload = object({ kind: t.UnionEnum(["emoji","sticker"]), name: text(32), data: base64 string })`.
    The `maxLength` of `data` is `attachmentDataLength(4194304)`, and the config limit is
    enforced in the module.
  - Requests `"emoji.list": empty`, `"emoji.rename": object({ id, name: text(32) })` and
    `"emoji.delete": object({ id })`.
- Modify: `backend/src/modules/realtime.ts`.
  - Construct `CustomEmojis` in the constructor next to `MessageStorage`.
  - Add dispatch cases near line 1856.
  - Add `customEmojis: this.customEmojis.list()` to the snapshot at about line 885.
  - Add `customEmojis: { used, limit, count, countLimit }` to the diagnostics `storage` at
    line 779.
  - Expose `uploadCustomEmoji(session, body)` and `customEmojiImage(id)` for `app.ts`. They
    authorize, call the module, audit, and broadcast.
- Test: `backend/tests/integration/custom-emojis.test.ts`

**Interfaces:**
- Produces, in `custom-emojis.ts`:
  - `export type CustomEmoji = { id: string; kind: "emoji" | "sticker"; name: string; mime: string; size: number; width: number; height: number; animated: boolean; createdBy: string | null; createdAt: number }`
  - `export class CustomEmojis`, constructed as
    `constructor(db: Store, limits: Config["limits"])`, with these methods:
    - `list(): CustomEmoji[]`, ordered by kind then name.
    - `get(id: string): CustomEmoji | undefined`
    - `image(id: string): { mime: string; data: string }`, with base64 data. Throws
      `NOT_FOUND`.
    - `create(actorId: string, input: { kind; name; data: string }): CustomEmoji`, which
      validates, then runs an `immediate` transaction that checks the count and
      `SUM(size)`.
    - `rename(id: string, name: string): CustomEmoji`
    - `remove(id: string): CustomEmoji`
    - `usage(): { used: number; count: number }`
- Produces events: `emoji.updated` (payload `CustomEmoji`) on create and rename, and
  `emoji.deleted` (payload `{ id }`), both sent through `broadcastAll`.
- Produces audit actions `emoji.created`, `emoji.renamed` and `emoji.deleted`. The target
  is the ID, with details `{ kind, name }` and, for a rename, `previousName`.
- Produces the response of `GET /api/v1/emojis/:id`: `{ mime, data }` as JSON. This
  replaces the raw-bytes response in the spec, to match the profile-picture loading path.
  The response sets `Cache-Control: private, max-age=31536000, immutable`.

- [ ] **Step 1: Write failing integration tests** in `custom-emojis.test.ts`. Use
  `fixture({ environment: { VOICE_LIMITS_STORED_CUSTOM_EMOJI_BYTES: "1048576", VOICE_LIMITS_CUSTOM_EMOJI_COUNT: "3" } })`
  where the test needs it, and build PNGs with a local helper.
  - `owner uploads an emoji; everyone sees it and can download it`. POST returns
    `CustomEmoji` with `kind: "emoji"`, the given name and a UUID `id`. A Member's socket
    receives `emoji.updated`. A Member's `GET /api/v1/emojis/:id` returns the same base64
    and `mime: "image/png"`. A new connection's `state.customEmojis` contains it.
  - `members without manageEmojis cannot upload, rename or delete`. Each returns
    `FORBIDDEN`.
  - `emoji over 128px or 256 KiB is rejected; a 320px sticker is accepted`. The first gets
    `INVALID_REQUEST`, the second gets 200 with `kind: "sticker"`.
  - `names are lowercase and unique per kind`:
    - `Party` → `INVALID_REQUEST`.
    - A second emoji named `party` → `CONFLICT`.
    - A sticker named `party` → OK.
  - `budget is exact`. With a 1 MiB budget, uploads filling it to exactly 1048576 bytes
    succeed, and the next one fails with `LIMIT`. Use stickers with a raised
    `VOICE_LIMITS_CUSTOM_STICKER_BYTES`, sized by padding the PNG with a valid ancillary
    chunk.
  - `count limit`. With a count of 3, the fourth upload fails with `LIMIT`.
  - `rename keeps the id; delete broadcasts and frees budget`. After a rename, `get` shows
    the new name and the same ID. After a delete, a member receives `emoji.deleted`, GET
    returns `NOT_FOUND`, and `admin.diagnostics` shows `storage.customEmojis.used` back
    to 0.
  - `losing manageEmojis mid-session revokes it`. The owner grants the Administrator role
    to a member, then removes it, and the member's `emoji.delete` gets `FORBIDDEN`.
- [ ] **Step 2:** Run `cd backend && bun test tests/integration/custom-emojis.test.ts` and
  expect FAIL.
- [ ] **Step 3: Implement the module and wiring.**
  - `create` decodes the base64 and checks it round-trips, the same check as in auth.
  - It calls `inspectImage`, then checks bytes and sides against the kind's limits.
  - Convert a unique-constraint violation on `(kind, name)` into `CONFLICT`.
- [ ] **Step 4:** Run the tests and `bun run check`, and expect PASS.
- [ ] **Step 5:** Commit: `git commit -m "Add custom emoji library API and storage budget"`.

### Task 4: Emojis in messages, reactions and stickers (server)

**Files:**
- Modify: `backend/src/security/html.ts:22-24`. Keep `data-emoji` on `span` when it
  matches `/^[0-9a-f-]{36}$/`.
- Modify: `backend/src/protocol/index.ts`.
  - `message.react` `emoji` becomes `text(64)`.
  - `message.send` gains `stickerId: optional(id)`.
- Modify: `backend/src/modules/realtime.ts`.
  - `reactToMessage` (line 1468) accepts `isEmoji(emoji) || (customReaction.test(emoji) && this.customEmojis.get(id)?.kind === "emoji")`,
    and anything else gets `INVALID_REQUEST`.
  - `sendMessage` (about line 1495):
    - When `stickerId` is present, require that the sticker exists with
      `kind === "sticker"`, that `text.trim()` is empty, and that there is no file. A
      violation gets `INVALID_REQUEST`.
    - Relax the existing check so a sticker counts as content.
    - Store `stickerId` on the row, and include it in the live reference used when
      persistence is off.
  - `messagePayload` (line 1373) emits `stickerId` when it's non-null.
- Test: `backend/tests/integration/custom-emojis.test.ts` (append) and
  `backend/tests/unit/security.test.ts` (append).

**Interfaces:**
- Consumes `CustomEmojis.get` from Task 3 and `customReaction` from Task 2.
- Produces `Message.stickerId?: string` on the wire, and the reaction string format
  `custom:<uuid>`.

- [ ] **Step 1: Write failing tests.**
  - Unit test `sanitizer keeps data-emoji UUIDs only`:
    - `<span data-emoji="3f2a…uuid">:x:</span>` is kept unchanged.
    - `data-emoji="javascript:x"` is stripped.
    - `data-emoji` on `<a>` is stripped.
  - Integration test `react with a custom emoji`. A Member reacts with `custom:<emojiId>`
    → OK, and the history reaction has `emoji === "custom:<emojiId>"`.
  - Integration test `react with a sticker id or unknown id` → `INVALID_REQUEST`.
  - Integration test `send a sticker`:
    - Sending `{ channelId, text: "", stickerId }` succeeds.
    - The channel receives the message with `stickerId`.
    - History returns `stickerId`.
    - `text: "hi"` together with a `stickerId` → `INVALID_REQUEST`.
    - An emoji-kind ID used as `stickerId` → `INVALID_REQUEST`.
  - Integration test `deleted sticker and emoji stay in history`. Delete both, then
    `message.history` still returns the message with `stickerId` and the reaction string.
- [ ] **Step 2:** Run
  `cd backend && bun test tests/unit/security.test.ts tests/integration/custom-emojis.test.ts`
  and expect FAIL.
- [ ] **Step 3:** Implement as listed under Files.
- [ ] **Step 4:** Run the same command plus `bun run test` (the full suite), and expect
  PASS.
- [ ] **Step 5:** Commit: `git commit -m "Support custom emojis in messages and reactions, and sticker messages"`.

### Task 5: SDK and protocol docs

**Files:**
- Modify: `sdk/src/types.ts`.
  - Add `CustomEmoji`.
  - Add `Message.stickerId?: string`.
  - Add `customEmojis?: boolean` and `customEmojiLimits?` to capabilities (next to
    `profilePictures`, line 279).
  - Add `customEmojis: CustomEmoji[]` to the snapshot type.
  - Add `customEmojis: StorageBudget & { count: number; countLimit: number }` to the
    diagnostics storage (line 109).
  - Add the request kinds `emoji.list`, `emoji.rename` and `emoji.delete`.
  - Add the events `emoji.updated` and `emoji.deleted`.
- Modify: `sdk/src/http.ts`. Add
  `emojis: { get(id): request<{ mime: string; data: string }>("GET", "emojis/" + id), post(body: { kind; name; data }): request<CustomEmoji>("POST", "emojis", body) }`
  to the API object at about line 231.
- Modify: `sdk/src/direct-crypto.ts`.
  - `encodeDirectContent(text, html?, stickerId?)` writes the rich envelope whenever
    `html` or `stickerId` is set.
  - `decodeDirectContent` returns `stickerId` when its value is a string.
- Modify: `docs/protocol.md` and `docs/protocol-v1.schema.json`. Cover:
  - the endpoints, requests and events
  - the `data-emoji` span and the `custom:` reaction
  - `stickerId`
  - the note that loading an emoji image used in a direct message is visible to the server
- Test: the existing SDK or frontend test for direct content. Add it to
  `frontend/tests/direct-crypto.test.ts`.

- [ ] **Step 1: Write failing test** `direct content round-trips a sticker`. The result of
  `decodeDirectContent(encodeDirectContent("", undefined, id))` equals
  `{ text: "", stickerId: id }`.
- [ ] **Step 2:** Run `cd frontend && bun test tests/direct-crypto.test.ts` and expect
  FAIL.
- [ ] **Step 3:** Implement the SDK changes and docs, then run `cd frontend && bun install`.
- [ ] **Step 4:** Run the test plus `cd frontend && bun run check`, and expect PASS.
- [ ] **Step 5:** Commit: `git commit -m "Add custom emoji and sticker types to SDK and protocol docs"`.

### Task 6: Client emoji store and rendering

**Files:**
- Create: `frontend/src/lib/chat/custom-emojis.ts`
- Modify: `frontend/src/lib/chat/rich-chat.ts:25-36`.
  - Allow `data-emoji` in `ALLOWED_ATTR` and `ADD_URI_SAFE_ATTR`.
  - Strip it unless the element is a `span` and the value matches the UUID pattern, the
    same way `data-mention` is handled.
- Modify: `frontend/src/lib/components/chat/RichMessage.svelte`.
  - Replace each `span[data-emoji]` with an `<img class="custom-emoji" alt=":name:">` once
    its image resolves.
  - Leave the `:name:` text in place when the ID is unknown.
  - Add the `.emoji-only` class to enlarge emojis when the message consists only of
    custom or Unicode emojis.
- Modify: `frontend/src/lib/components/chat/ChatMessage.svelte`.
  - Reactions: `custom:<id>` renders the image, or `:deleted:` greyed when unknown.
  - Render a `stickerId` message as an image of at most 160 px, opening `MediaViewer` when
    clicked. Show a `chat.stickerDeleted` placeholder when the sticker is unknown.
- Modify: `frontend/src/lib/components/chat/DirectConversation.svelte`. Pass the decoded
  `stickerId` through to the same rendering.
- Modify the workspace or session state (where `bannerImageUrl` and `motd` from the
  snapshot are stored): keep `customEmojis` from the snapshot, and apply `emoji.updated`
  and `emoji.deleted` events.
- Test: `frontend/tests/custom-emojis.test.ts`

**Interfaces:**
- Produces in `custom-emojis.ts`:
  - `export function emojiSpan(emoji: { id: string; name: string }): string`, which
    returns `<span data-emoji="${id}">:${name}:</span>`.
  - `export function parseCustomReaction(value: string): string | null`, which returns the
    UUID or null.
  - `export function createCustomEmojiImageCache(load: (id: string) => Promise<{ mime: string; data: string }>)`,
    which returns `{ get(id: string): Promise<string | undefined> }`.
    - Values are data URLs.
    - The cache is an LRU of 512 entries with no expiry.
    - A failure is remembered for 30 s, as in `profile-picture.ts`.
  - `export function replaceTypedShortcodes(text: string, emojis: CustomEmoji[]): { text: string; html: string } | null`,
    which converts exact `:name:` matches of kind `emoji`. It returns null when there are
    none.

- [ ] **Step 1: Write failing tests.**
  - `emojiSpan` returns the exact string above.
  - `parseCustomReaction`:
    - `"custom:" + uuid` → uuid
    - `"😀"` → null
    - `"custom:nope"` → null
  - Cache: two `get` calls produce one `load` call, and the result starts with
    `data:image/gif;base64,`. A failed load returns undefined, and a call within 30 s
    doesn't call `load` again.
  - `replaceTypedShortcodes("hi :party: :nope:", [party])` → its `html` contains one
    `data-emoji` span and the literal `:nope:`.
  - `sanitizeRichHtml` keeps a valid `data-emoji` span and strips `data-emoji="x"`.
- [ ] **Step 2:** Run `cd frontend && bun test tests/custom-emojis.test.ts` and expect
  FAIL.
- [ ] **Step 3:** Implement the helpers and the component changes.
- [ ] **Step 4:** Run the test and `bun run check`, and expect PASS.
- [ ] **Step 5:** Commit: `git commit -m "Render custom emojis, custom reactions and stickers"`.

### Task 7: Pickers and composer

**Files:**
- Modify: `frontend/src/lib/components/EmojiPicker.svelte`.
  - Accept a `customEmojis: CustomEmoji[]` prop and pass it to the picker's `customEmoji`
    option as `{ name, shortcodes: [name], url, category: $_("emoji.serverCategory") }`.
  - Pass the URL from the image cache.
  - `onpick` receives either a Unicode string or `{ customId: string }`.
- Create: `frontend/src/lib/components/chat/StickerPicker.svelte`. A popover grid of
  stickers that calls `onpick(stickerId)`.
- Modify: `frontend/src/lib/components/chat/ChatComposer.svelte`.
  - A custom emoji pick inserts `emojiSpan` into the rich editor.
  - A sticker button next to the emoji button sends `message.send` with `text: ""` and
    `stickerId` straight away. In DMs it uses `encodeDirectContent("", undefined, stickerId)`.
  - On send, run `replaceTypedShortcodes` on plain text.
- Modify: `frontend/src/lib/components/chat/ChatMessage.svelte`. The reaction picker
  sends `custom:<id>` for custom picks.
- Modify: `frontend/src/lib/i18n/locales/en.json`. Add `emoji.serverCategory`,
  `chat.sticker`, `chat.stickers`, `chat.stickerDeleted` and `chat.noStickers`.

- [ ] **Step 1:** Run `cd frontend && bun run check` and `bun test`. Expect PASS before the
  change.
- [ ] **Step 2:** Implement. Use the `svelte:svelte-file-editor` agent or the svelte MCP
  autofixer on every `.svelte` file you touch.
- [ ] **Step 3:** Run `bun run check` and `bun test tests/i18n.test.ts`, and expect PASS.
- [ ] **Step 4:** Manual check with `bun run dev` against a local backend:
  - Pick a server emoji and see it in the message.
  - React with it.
  - Send a sticker in a channel and in a DM.
  - Type `:name:` and see it converted.
- [ ] **Step 5:** Commit: `git commit -m "Add custom emoji and sticker pickers"`.

### Task 8: Administration UI and metrics

**Files:**
- Create: `frontend/src/lib/components/server/CustomEmojiManager.svelte`.
  - A kind toggle (emoji or sticker), a name field (validated with `^[a-z0-9_]{2,32}$`
    client-side), and a file input that accepts `image/png,image/gif,image/webp`.
  - Check the size client-side against `customEmojiLimits` from the server info before
    uploading.
  - A list grouped by kind, with preview, name (inline rename), size, uploader and delete
    (with confirmation).
  - A usage meter showing `used` against `limit` and `count` against `countLimit`.
- Modify: `frontend/src/lib/components/server/ServerAdministration.svelte:559`. Add an
  "Emojis & stickers" tab, shown when `serverPermissions` includes `manageEmojis`.
- Modify: `frontend/src/lib/components/server/ServerMetrics.svelte`. Add a
  "Custom emojis" storage row.
- Modify: `en.json`. Add the `admin.tabs.emojis` and `admin.emojis.*` strings and
  `metrics.customEmojis`.
- Modify: `backend/tests/e2e/frontend-sdk.ts`. Add a flow where the owner uploads an emoji
  in the admin tab and a member sees it in the picker.

- [ ] **Step 1:** Add the e2e flow, then run `cd frontend && bun run build` and
  `cd backend && bun run test:e2e:frontend`. Expect FAIL.
- [ ] **Step 2:** Implement, using the svelte autofixer on each `.svelte` file.
- [ ] **Step 3:** Rebuild the frontend, then run `bun run test:e2e:frontend`,
  `cd frontend && bun run check` and `bun test`. Expect PASS.
- [ ] **Step 4:** Commit: `git commit -m "Add emoji and sticker administration"`.

### Task 9: Whole-branch verification

- [ ] Run `cd backend && bun run check && bun run test`. Expect PASS.
- [ ] Run `cd frontend && bun run check && bun test && bun run build`. Expect PASS.
- [ ] Run `cd backend && bun run test:e2e:frontend`. Expect PASS.
