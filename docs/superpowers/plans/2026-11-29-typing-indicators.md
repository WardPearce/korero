# Typing Indicators Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Show "Alice is typing…" in channel chat and direct messages, with a per-device setting to stop sending your own indicator.

**Architecture:** The client sends a `chat.typing` ping at most every 3 s while drafting a message. The server checks access and relays a `chat.typing` event, storing nothing. Both session implementations (the SDK `KoreroSession` for the browser and mobile, and `frontend/electron/session.mjs` for the desktop app) record received pings in `VoiceState.typing`. The UI filters entries newer than 6 s for the open conversation.

**Tech Stack:** Bun + Elysia backend (`bun test`), TypeScript SDK (`bun test`), SvelteKit/Svelte 5 frontend, Electron main process (plain `.mjs`).

**Spec:** `docs/superpowers/specs/2026-11-29-typing-indicators-design.md`

## Global Constraints

- Send interval: at most one ping per conversation every **3000 ms**. Display expiry: **6000 ms** after the last ping.
- Protocol is additive v1: request `chat.typing` `{ channelId } | { accountId }` → `{}`. Event `chat.typing` `{ channelId, accountId, displayName }` for channels, `{ accountId, displayName }` for direct messages.
- Capability flag `typingIndicators: true` in `/api/v1/server/info`. Clients never send pings to servers without it.
- Setting copy: **"Send typing indicators"**, on by default, stored per device. Turning it off only stops sending.
- Label copy: `"{A} is typing…"`, `"{A} and {B} are typing…"`, `"Several people are typing…"` (3 or more). Use the `…` character.
- Never show your own account (any of your devices) as typing.
- Edits to existing messages never send pings. Failed pings are ignored silently.
- Spec deviation (builder's call): the setting goes on **Settings → Chat** (`routes/settings/chat`), not the general page. That page already holds this device's chat preferences.

## Review Focus

1. **Reader leakage:** a member who can't read a channel (no `text` permission, or a password channel they aren't inside) must never get its typing events. Pinned in Task 1.
2. **Stuck indicator after send:** once Alice's message arrives, her indicator must disappear immediately, not after 6 s. Pinned in Tasks 2 and 3.
3. **Programmatic editor updates:** Tipex `onupdate` also fires when the composer is filled for an edit or cleared after sending. Neither may send a ping. Pinned in Task 4 (`shouldPing` guard) and checked in Task 5.
4. **Older servers:** with `typingIndicators` missing, the client must send nothing. If it did, the server's unknown-type `INVALID_REQUEST` would flood the console. Pinned in Task 5 (the `sendTyping` gate).
5. **Unbounded state:** a busy channel must not grow `VoiceState.typing` forever. Adding an entry prunes expired ones. Pinned in Task 2.

---

### Task 1: Server `chat.typing` request and event

**Files:**
- Modify: `backend/src/protocol/index.ts` (add to `payloads`, near `direct.poke`)
- Modify: `backend/src/modules/realtime.ts` (rate limit near `pokeRate` at line ~98; a `case "chat.typing"` in the request switch near `direct.poke`)
- Modify: `backend/src/app.ts:215` (add `typingIndicators: true`)
- Modify: `docs/protocol.md` (request table near `presence.set`, events table, short paragraph after the AFK section)
- Regenerate: `docs/protocol-v1.schema.json` via `bun scripts/protocol-schema.ts` (run in `backend/`)
- Create: `backend/tests/integration/typing.test.ts`

**Interfaces:**
- Produces: request `"chat.typing": t.Union([object({ channelId: id }), object({ accountId: id })])`. Event type `"chat.typing"` with the payloads in Global Constraints. `displayName` is `actor.displayName`.

- [ ] **Step 1: Write the failing test** `backend/tests/integration/typing.test.ts`, following `pokes.test.ts` (`fixture`, `server.owner()`, `server.register`, `server.ws`, `until`, close the sockets and `server.cleanup()` in `finally`).
  - `test("channel typing reaches readers only, never the sender's devices")`:
    - Setup: the owner plus a second owner device (`server.ws(owner)` twice), and `Reader` and `Blocked` registered as Members. Promote Reader with `owner.rpc("role.add", { accountId: reader.account.id, role: "Moderator" })`. Create a channel as owner with `channel.create`. Revoke text for Members with `owner.rpc("channel.override", { channelId, role: "Member", permission: "text", allow: false })`.
    - Reader runs `channel.view` on the channel. Blocked doesn't (their view is refused).
    - The owner sends `chat.typing { channelId }` and expects `{}`.
    - Assert: Reader receives exactly one `chat.typing` with payload `{ channelId, accountId: owner.account.id, displayName: "Owner" }`. Blocked and the owner's second device receive none. Before asserting "none", wait for Reader's event with `until`.
  - `test("non-readers cannot send channel typing")`: blocked sends `chat.typing { channelId }` and it rejects with `"FORBIDDEN"`. An unknown channel ID rejects with `"NOT_FOUND"`.
  - `test("direct typing reaches only the recipient's devices")`: alice; bob with two devices (use the `testIdentity`/login pattern from `pokes.test.ts`); carol. Alice sends `chat.typing { accountId: bob.account.id }` and expects `{}`. Both bob devices receive a payload equal to `{ accountId: alice.account.id, displayName: "Owner" }`, with no `channelId` key. Carol and alice receive none. Typing to yourself rejects with `"INVALID_REQUEST"`. After bob's sockets close, `chat.typing { accountId: bob }` still resolves `{}`.
  - `test("typing is rate limited per account")`: send `chat.typing` in a loop of 41 requests. Expect at least one rejection with `"RATE_LIMITED"` (the code `RateLimit.take` throws; confirm it in `backend/src/security/errors.ts`).
  - `test("server info advertises typing indicators")`: `server.call("/api/v1/server/info")`, then `payload.typingIndicators === true`.

- [ ] **Step 2: Run it and confirm it fails.** `cd backend && bun test tests/integration/typing.test.ts`. Expected: FAIL with `INVALID_REQUEST` on `chat.typing`.

- [ ] **Step 3: Implement.**
  - Protocol: add the `chat.typing` payload.
  - Realtime: add `private readonly typingRate = new RateLimit(40);` (per minute). Then `case "chat.typing"`:
    - Call `this.typingRate.take(actor.id)` first.
    - With a `channelId`: `const channel = this.channel(channelId)`. If `!this.canChat(peer, channel)`, `fail("FORBIDDEN")`. Then `this.broadcast(this.chatAudience(channel).filter((p) => p.account?.id !== actor.id), "chat.typing", { channelId, accountId: actor.id, displayName: actor.displayName })`.
    - With an `accountId`: `this.require(actor, "sendDirectMessages")`. If it's the actor's own ID, `fail("INVALID_REQUEST")`. If `isBanned(this.db, accountId)`, return `{}`. Otherwise `this.broadcast(this.activeDevices(accountId), "chat.typing", { accountId: actor.id, displayName: actor.displayName })`.
    - Return `{}`.
  - Add `typingIndicators: true` to server info.

- [ ] **Step 4: Run the tests and confirm they pass.** `cd backend && bun test tests/integration/typing.test.ts && bun run check`. Expected: PASS, no type errors.

- [ ] **Step 5: Document and regenerate the schema.**
  - Request table row: `` | `chat.typing` | `channelId` or `accountId` | `{}` | ``.
  - Events row: `` | `chat.typing` | `channelId?, accountId, displayName` (no `channelId` for direct messages) | ``.
  - Paragraph: pings are ephemeral and never stored. Clients send at most one every 3 s while drafting and treat an indicator as ended 6 s after the last ping or when that account's message arrives. Channel pings need chat access and reach chat readers other than the sender's account. Direct pings reach the recipient's online devices and succeed silently when the recipient is offline. Servers advertise `typingIndicators`.
  - Run `cd backend && bun scripts/protocol-schema.ts`. Expected: `docs/protocol-v1.schema.json` diff adds `chat.typing`.

- [ ] **Step 6: Run the full backend suite.** `cd backend && bun test`. Expected: all pass.

- [ ] **Step 7: Commit.** `git add backend docs/protocol.md docs/protocol-v1.schema.json && git commit -m "Add chat.typing request and event"`

---

### Task 2: SDK typing state and send method

**Files:**
- Modify: `sdk/src/types.ts` (new `TypingEntry`; `VoiceState.typing?`; `ServerInfo.typingIndicators?` near `richChat?` at ~258)
- Modify: `sdk/src/session.ts` (event map ~line 40-51; `show()` ~445; `event()` ~461; a method near `poke()` ~664; reset alongside `lastMention = undefined` ~693)
- Modify: `sdk/src/index.ts` if types are re-exported explicitly
- Test: `sdk/tests/client.test.ts` (new test using the same fake-transport harness)

**Interfaces:**
- Produces:
  - `export interface TypingEntry { channelId?: string; accountId: string; displayName: string; at: number }`. `at` is the receiver's `Date.now()`.
  - `export const typingExpiryMs = 6000` (exported from `types.ts`).
  - `VoiceState.typing?: TypingEntry[]`.
  - `KoreroSession.typing(target: { channelId: string } | { accountId: string }): Promise<unknown>` sends `rpc("chat.typing", target)`.
  - A `typing: TypingEntry` event in the session's event map.

- [ ] **Step 1: Write the failing test** `test("tracks typing pings and clears them when that member's message arrives")`. Reuse the harness from the first test (extract a small local `connectHarness()` helper if that keeps it DRY). After connect, follow a channel:
  - `receive({ type: "chat.typing", payload: { channelId: "channel", accountId: "alice", displayName: "Alice" } })`. Expect `client.state.typing` to contain `{ channelId: "channel", accountId: "alice", displayName: "Alice" }` (`expect.objectContaining`). A `typing` listener has been called once.
  - A second identical ping leaves the length at 1 (replace, not append).
  - A ping from `account.id` (self) is ignored.
  - A direct ping `{ accountId: "bob", displayName: "Bob" }` adds an entry with no `channelId`.
  - `receive message.created { channelId: "channel", senderId: "alice", ... }` removes alice's channel entry. `receive direct.created` with `senderId: "bob"` and `recipientId: account.id` removes bob's direct entry (the packet may fail to decrypt. Clear the entry before or regardless of `addDirectMessage`).
  - Pruning: set `Date.now` via `spyOn(Date, "now")` to 7000 ms later, receive a ping from `carol`, and expect any earlier entries to be pruned. Restore the spy.
  - `await client.typing({ channelId: "channel" })`, then `requests` contains `{ type: "chat.typing", payload: { channelId: "channel" } }`.

- [ ] **Step 2: Run it and confirm it fails.** `cd sdk && bun test`. Expected: FAIL (`state.typing` undefined / `client.typing` not a function).

- [ ] **Step 3: Implement.** Add a private `typingEntries: TypingEntry[] = []`, included in `show()` as `typing: this.typingEntries`.
  - On `chat.typing` (skip if `accountId === snapshot.account.id`): drop entries with `now - at > typingExpiryMs`, and drop any entry with the same `(channelId ?? null, accountId)`. Then push `{ ...payload, at: now }`, `show()`, and emit `typing`.
  - On `message.created`: remove the entry matching `(message.channelId, message.senderId)`.
  - On `direct.created`: remove the direct entry for `message.senderId`.
  - Reset `typingEntries` to `[]` wherever `lastMention` is reset (disconnect/new socket).
  - Add `typing(target)`.

- [ ] **Step 4: Run the tests and confirm they pass.** `cd sdk && bun test && bun run check`. Expected: PASS.

- [ ] **Step 5: Commit.** `git add sdk && git commit -m "Track typing indicators in the SDK session"`

---

### Task 3: Desktop session parity and the `sendTyping` client helper

**Files:**
- Modify: `frontend/electron/session.mjs` (`offlineView` line 22 adds `typing: []`; event handling near `message.created` ~375 and `direct.created` ~399)
- Modify: `frontend/electron/desktop.mjs` (a `case "send_typing"` near `send_message` ~182)
- Modify: `frontend/src/lib/connection/client.ts` (export `sendTyping`; re-export `TypingEntry`, `typingExpiryMs`)

**Interfaces:**
- Consumes: `TypingEntry`, `typingExpiryMs`, `KoreroSession.typing` from Task 2.
- Produces: `export function sendTyping(origin: string, connectionId: string, target: { channelId: string } | { accountId: string }): Promise<unknown>`. Desktop: `call("send_typing", { origin, connectionId, ...target })`. Browser: `browserSessions.session(origin)`, throw if `connectionId` changed (same as `channelSearch`), then `.typing(target)`.

- [ ] **Step 1: Implement desktop state.** In `session.mjs`, mirror Task 2's rules exactly: ignore self, replace same key, prune entries older than 6000 ms on add, and clear on `message.created`/`direct.created` from that sender. Do this through `this.#show({ typing })`. Define a local `const typingExpiryMs = 6000` (this file keeps its own copies, as with `applyReaction`).

- [ ] **Step 2: Implement the `send_typing` command.** In `desktop.mjs`: take `const session = this.#connection(connectionId)`. Build the target from `typeof channelId === "string" ? { channelId } : { accountId: args.accountId }`, and reject anything else with `throw new Error("Unsupported server operation.")`. Then `session.run((wire) => wire.rpc("chat.typing", target))`.

- [ ] **Step 3: Add `sendTyping` to `client.ts`.**

- [ ] **Step 4: Verify.** `cd frontend && node --check electron/session.mjs && node --check electron/desktop.mjs && bun run check`. Expected: no errors.

- [ ] **Step 5: Commit.** `git add frontend/electron frontend/src/lib/connection/client.ts && git commit -m "Relay typing indicators through the desktop session"`

---

### Task 4: Typing helpers and the setting

**Files:**
- Create: `frontend/src/lib/chat/typing.ts`
- Create: `frontend/tests/typing.test.ts`
- Modify: `frontend/src/lib/chat/chat-display.ts` (add `sendTypingIndicators: boolean`, default `true`, read with the same `typeof === "boolean"` guard)
- Modify: `frontend/src/routes/settings/chat/+page.svelte` (a new `settings-card` section)

**Interfaces:**
- Consumes: `TypingEntry`, `typingExpiryMs` from `client.ts` (Task 3).
- Produces:
  - `activeTypers(entries: readonly TypingEntry[] | undefined, target: { channelId: string } | { accountId: string }, now: number): string[]`. Returns display names of entries younger than `typingExpiryMs` that match the target. For a channel target, the `channelId` must equal. For an account target, the entry has no `channelId` and its `accountId` equals. Sorted by `at`.
  - `typingLabel(names: readonly string[]): string`. Returns `""` for 0, then the copy from Global Constraints.
  - `createTypingThrottle(send: () => void, intervalMs = 3000, now = () => Date.now()): () => void`. Calls `send` at most once per interval.
  - `shouldPing(text: string, editing: boolean): boolean`. Returns `!editing && text.trim().length > 0`.

- [ ] **Step 1: Write the failing tests** in `frontend/tests/typing.test.ts` (`bun:test`, style as in `mentions.test.ts`):
  - `activeTypers` returns `["Alice"]` for a channel target with one fresh entry. It excludes an entry with `at = now - 6001`, entries for another channel, and direct entries. A direct target only matches the entry with no `channelId` and the same `accountId`.
  - `typingLabel([])` is `""`. `["Alice"]` gives `"Alice is typing…"`. `["Alice","Bob"]` gives `"Alice and Bob are typing…"`. Three names give `"Several people are typing…"`.
  - `createTypingThrottle` with a fake clock: calls at t=0, 1000 and 2999 send once. A call at t=3000 sends a second time.
  - `shouldPing("  ", false)` is false, `shouldPing("hi", true)` is false, and `shouldPing("hi", false)` is true.
  - `readChatDisplay()` with nothing saved has `sendTypingIndicators: true`. If saved as `false`, it reads `false`. Stub `globalThis.localStorage` with a minimal `Map`-backed `getItem`/`setItem` object and restore it afterwards.

- [ ] **Step 2: Run them and confirm they fail.** `cd frontend && bun test tests/typing.test.ts`. Expected: FAIL, module not found.

- [ ] **Step 3: Implement `typing.ts` and the `chat-display` field.**

- [ ] **Step 4: Add the settings card** after the "Message display" card:
  - Heading `Privacy` (`id="chat-privacy-heading"`).
  - `<Checkbox label="Send typing indicators" bind:checked={() => display.value.sendTypingIndicators, (sendTypingIndicators) => update({ sendTypingIndicators })} />`.
  - Hint: "Lets others see when you're writing a message. You still see when others are typing."
  - Keep "Reset to defaults" to the message display fields only. It calls `update({ ...defaultChatDisplay, sendTypingIndicators: display.value.sendTypingIndicators })`, and the `isDefault` check stays unchanged.

- [ ] **Step 5: Run the tests and checks.** `cd frontend && bun test tests && bun run check`. Expected: PASS, no svelte-check errors. Run the Svelte autofixer on the edited `.svelte` file.

- [ ] **Step 6: Commit.** `git add frontend/src/lib/chat frontend/tests/typing.test.ts frontend/src/routes/settings/chat && git commit -m "Add typing helpers and a setting to stop sending typing indicators"`

---

### Task 5: Composer pings and the indicator line

**Files:**
- Modify: `frontend/src/lib/workspace.ts` (add `sendTyping`)
- Modify: `frontend/src/routes/+layout.svelte` (implement it in the workspace object near `richChat` ~255)
- Modify: `frontend/src/lib/components/chat/ChatComposer.svelte` (`ontyping` prop; call it from Tipex `onupdate` ~448 and the plain `Input` `oninput` ~467)
- Create: `frontend/src/lib/components/chat/TypingIndicator.svelte`
- Modify: `frontend/src/lib/components/chat/ChatView.svelte` (~438) and `DirectConversation.svelte` (~351)

**Interfaces:**
- Consumes: `sendTyping` (Task 3); `activeTypers`, `typingLabel`, `createTypingThrottle`, `shouldPing` (Task 4); `VoiceState.typing` (Task 2).
- Produces:
  - `Workspace.sendTyping(target: { channelId: string } | { accountId: string }): void`. Fire and forget. A no-op unless `serverInfo?.typingIndicators === true`, `chatDisplay.sendTypingIndicators`, and the focused connection is online. Calls `sendTyping(serverOrigin, connectionId, target).catch(() => {})`.
  - `ChatComposer` prop `ontyping?: () => void`.
  - `<TypingIndicator target={{ channelId } | { accountId }} />`.

- [ ] **Step 1: Wire up the workspace.** Add `sendTyping` to the interface and implement it in `+layout.svelte`, using the connection ID the other chat commands use.

- [ ] **Step 2: Wire up the composer.** In both input paths, after updating `message`, run `if (shouldPing(message, Boolean(editing))) ontyping?.()`. The `onupdate` that runs while `fill()` prefills an edit is covered by `editing`. Clearing after send yields empty text and is covered by `trim()`. The parent owns the throttle.

- [ ] **Step 3: Build the indicator component.**
  - It reads `workspace.view.typing` and keeps a `now` `$state`. While `activeTypers(...)` for `Date.now()` is non-empty, an `$effect` runs a 1000 ms `setInterval` that updates `now`, and clears it on cleanup or when the list empties.
  - It renders `<p class="typing-indicator" aria-live="polite">{typingLabel(names)}</p>` with a fixed `min-height` (one line of `--type-small`) and the muted text colour from existing chat styles, so the layout never jumps.
  - Run the Svelte autofixer on it.

- [ ] **Step 4: Place it in both views.**
  - In `ChatView`: `const ping = createTypingThrottle(() => workspace.sendTyping({ channelId: currentChannel!.id }))`. Recreate it when the channel changes (`$derived.by`). Render `<TypingIndicator target={{ channelId: currentChannel.id }} />` directly above `<ChatComposer … ontyping={ping} />`.
  - In `DirectConversation`: do the same with `{ accountId }`. Pass `ontyping` only when `canSend`.

- [ ] **Step 5: Verify.** `cd frontend && bun run check && bun test tests`. Expected: PASS.

- [ ] **Step 6: Manual check in the real app** (use the `run` skill). Start the backend and the frontend dev server and sign in two browser profiles to one channel.
  - Typing in A shows "Owner is typing…" in B within a second, and it disappears about 6 s after A stops, or immediately when A sends.
  - Editing a message in A shows nothing in B.
  - Turn the setting off in A. Typing shows nothing in B, and B typing still shows in A.
  - Repeat the typing check in a verified DM.

- [ ] **Step 7: Rebuild and run the frontend e2e.** `cd frontend && bun run build && cd ../backend && bun run test:e2e:frontend`. Expected: PASS. The e2e uses the built dist, so rebuild first. Update any label assertions the new line affects.

- [ ] **Step 8: Commit.** `git add frontend && git commit -m "Show typing indicators in channel chat and direct messages"`
