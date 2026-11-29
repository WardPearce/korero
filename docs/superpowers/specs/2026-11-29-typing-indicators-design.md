# Typing indicators — design

## Intent

Show "Alice is typing…" in channel chat and direct messages, so the app feels more
complete. Each device can turn off sending its own indicator from Settings.

- **Goals:** a live indicator in channel chat and DMs, and a per-device switch to stop sending.
- **Non-goals:** status or Do Not Disturb (dropped from scope), read receipts, and
  showing typing anywhere outside the open conversation (the sidebar, for example).
- **Anti-goals:** typing state stored on the server, indicators that stay stuck after
  a disconnect, and leaking typing to people who can't read the channel.

## Approaches

- **A. Short-lived pings relayed by the server (chosen).** The client sends a ping
  at most every ~3 s while typing. Receivers show the indicator until ~6 s pass without one.
  Nothing is stored. A dropped connection times out by itself.
- B. Explicit start and stop, with the server tracking the state. Rejected: the state
  goes stale on disconnect and snapshots would have to carry it. Too much for the benefit.
- C. Encrypted typing signals inside DMs. Rejected: the server already sees DM
  participants from sends and pokes, so encryption hides nothing and adds crypto work.

## Design

**Protocol (v1, additive)**

- Request `chat.typing`, payload `{ channelId }` or `{ accountId }`. Reply `{}`.
  - Channel: the caller must pass `canChat` for that channel. The server broadcasts
    to `chatAudience(channel)`, except the sender's own connections.
  - Direct: requires `sendDirectMessages`, and the target can't be the caller or a
    banned account. The server sends to the recipient's `activeDevices`. If the
    recipient is offline it still replies `{}` and sends nothing.
  - Rate limit: a per-account token bucket like `pokeRate`, sized for one ping every
    ~3 s plus a small burst. Requests over the limit fail with the usual rate-limit error.
- Event `chat.typing`: `{ channelId, accountId, displayName }` for channels, and
  `{ accountId, displayName }` for direct messages (the sender is the conversation).
- Capability flag `typingIndicators: true` in the server's features list. Clients
  don't send pings to servers without it.
- Document the request in `docs/protocol.md`, add it to the protocol schema, and
  add it to the SDK's operation types.

**SDK**

- `session.typing({ channelId } | { accountId })`.
- A `typing` event, emitted for pings from other accounts only.

**Frontend**

- Sending: the composer sends a ping on input when the draft isn't empty and at
  least 3 s have passed since the last one. It only does this when the server
  supports it and the setting is on. Edits to existing messages don't send pings.
  Failures are ignored silently. DMs only send pings from a conversation that can send.
- Receiving: a map per conversation from accountId to an expiry time (now + 6 s).
  A `message.created` or direct message from that account clears its entry. Your
  own account is ignored (other devices included).
- Display: one line just above the composer in `ChatView` and `DirectConversation`:
  "Alice is typing…", "Alice and Bob are typing…", or "Several people are typing…"
  (3 or more). The line takes a fixed height so the layout doesn't jump, and uses
  `aria-live="polite"`.
- Setting: "Send typing indicators", on by default, stored in `preferences.local`
  for this device. It sits on the general settings page. Turning it off only stops
  sending; you still see other people typing.

**Tests**

- Backend integration: channel pings reach readers but not non-readers or the
  sender. DM pings reach only the recipient's devices. The rate limit applies.
  Non-chatters get `FORBIDDEN`.
- Frontend/unit: expiry, clear-on-message, and the label wording.
  Update the e2e tests if labels change.

## Left to the builder

The exact rate-limit numbers, the styling of the indicator line (match the
existing muted text), and where the SDK keeps its typing event types.
