# Talk power — design

## Intent

A TeamSpeak-style talk power system for running orderly voice channels (events, meetings,
moderated rooms). Each channel sets how much talk power you need to speak in it. Each role
carries a talk power. People below the bar can still join and listen. They can ask to talk,
and moderators can let them talk for a while from the member's right-click menu.

- **Goals:**
  - A needed talk power on every channel.
  - A talk power on every role. An account's talk power is the highest of its roles.
  - Speaking requires the `speak` permission *and* talk power ≥ the channel's needed talk power.
  - A temporary grant from the member context menu. It lasts until the person leaves the
    channel, a moderator revokes it, or an optional expiry passes.
  - A "request to talk" with a raised-hand marker that moderators can act on.
- **Non-goals:**
  - Per-account permanent talk power (use roles for that).
  - Grants that survive leaving the channel, a reconnect, or a server restart.
  - A queue or ordering of requests.
  - "Set talk power to N" on a person. A grant is a yes/no override for the one channel
    they're in, so a number would add nothing.
- **Anti-goals:**
  - Talk power replacing or weakening the `speak` permission.
  - Someone below the bar sending audio, screen share, camera, or whispers anyway.
  - A grant or request sticking around after the person leaves the channel.

## Approaches

- **A. Grants and requests live on the connection, in memory (chosen).** This follows the
  existing `placedChannelId` / `placementMuted` pattern. Leaving or disconnecting clears both,
  and the server's regular tick checks expiries. A restart drops active grants, but everyone
  reconnects and rejoins then anyway, which fits "until they leave".
- B. Grants stored in the database (account + channel + expiry). Rejected: it needs extra
  tables and cleanup on leave. Also, a reconnect would bring a grant back, which works against
  "until they leave the channel".

The talk power *numbers* (on roles and channels) are configuration and live in the database
under both approaches.

## Design

### Data

- Migration `0034_talk_power.sql`:
  - `roles.talk_power INTEGER NOT NULL DEFAULT 0`
  - `channels.needed_talk_power INTEGER NOT NULL DEFAULT 0`
  - Update `schema.ts` and the drizzle snapshot to match.
- Range 0–1000 for both, validated in the protocol.
- New permission `grantTalkPower`:
  - Added to `permissions` and `channelPermissions`, so channel overrides can scope it.
  - On by default for Moderator, Administrator, and Owner.
  - The migration inserts it into `permissions` and grants it to existing Moderator rows, the
    same way earlier permission migrations did (see `0032_activity_permissions.sql`).
- Built-in role defaults (proposal): Guest 0, Member 0, Moderator 50, Administrator 75,
  Owner 100. Every channel defaults to 0, so nothing changes until an admin raises a channel's
  bar.
- **Owner always passes the talk power check.** This way a misconfigured channel can't lock out
  the server owner.

### Server rules

- `hub.canSpeak(peer, channel)` keeps its current check and adds a talk power check:
  `owner || grantedHere || maxRoleTalkPower(account) >= channel.neededTalkPower`, where
  `grantedHere` means `peer.talkGrant?.channelId === channel.id`. Everything already gated on
  `canSpeak` (audio send in `voice-media.ts`, screen share, camera, and whispers in
  `snapshot.ts`) follows automatically.
- `canWhisper` also checks talk power in the **target** channel (account talk power ≥ that
  channel's bar). A temporary grant doesn't carry over to other channels.
- A moderator placement (`channel.move` into a channel without `speak`) does **not** grant
  talk power. Placement stays as it is.
- New fields on `Peer`:
  - `talkGrant: { channelId: string; expiresAt: number | null; actorId: string } | null`
  - `talkRequest: { message: string; requestedAt: number } | null`
  - `leave()` clears both.
- When access changes, re-evaluate and stop sending if someone can no longer speak (`recheck` /
  `recheckAll`, plus `memberChanged` so clients update):
  - a role's talk power changes
  - an account's roles change
  - a channel's needed talk power changes
  - a grant is revoked or expires
- The server's regular tick (the same loop that does AFK) expires grants. Expiry should land
  within a few seconds, so it doesn't belong in the once-a-minute prune.

### Protocol (additive)

- Role definitions gain `talkPower`. The `role.create` and `role.update` payloads accept
  `talkPower`, editable under the same rules as `mentionable`.
- Channels gain `neededTalkPower`, in snapshots, `channel.create`, and `channel.update`.
  Changing it needs `editChannels`, like other channel details.
- Member payloads (`hub.member`) gain:
  - `canTalk: boolean`, whether they pass the talk power check in their current channel
    (independent of mute)
  - `talkGranted: { expiresAt: number | null } | null`
  - `talkRequest: { message: string; requestedAt: number } | null`
- Request `talk.request`, payload `{ message?: string }` (≤ 100 characters):
  - Only valid while in a channel where the caller has `speak` but not talk power. Otherwise
    `FORBIDDEN`.
  - Sets or replaces the request and fires `memberChanged`.
  - Rate-limited like pokes.
- Request `talk.cancelRequest`, payload `{}`, clears your own request.
- Request `talk.grant`, payload `{ connectionId, expiresInSeconds?: number | null }`:
  - Needs `grantTalkPower` in the target's current channel, plus `requireSubordinate`, the
    same rule as server mute.
  - Sets `talkGrant`, clears `talkRequest`, and is audited as `talk.granted`.
  - Allowed durations: 300, 900, 3600, or null (until they leave).
- Request `talk.revoke`, payload `{ connectionId }`:
  - Same permission check.
  - Clears the grant, stops sending if they now fail `canSpeak`, and is audited as
    `talk.revoked`.
- Request `talk.dismissRequest`, payload `{ connectionId }`, same permission check, clears
  someone's request.
- Capability flag `talkPower: true`.
- Docs: `docs/protocol.md`, the protocol schema (`scripts/protocol-schema.ts` →
  `docs/protocol-v2.schema.json`), and the SDK operation types.

### SDK

- Types: `Member.canTalk`, `Member.talkGranted`, `Member.talkRequest`,
  `Channel.neededTalkPower`, and the role `talkPower`.
- Methods: `requestTalk(message?)`, `cancelTalkRequest()`,
  `grantTalk(connectionId, expiresInSeconds?)`, `revokeTalk(connectionId)`, and
  `dismissTalkRequest(connectionId)`.
- After editing `sdk/src`, run `bun install` in `frontend`.

### Frontend

- **Channel tree (`ChannelMember.svelte`):**
  - A member with `canTalk === false` gets a distinct "no talk power" mic icon, with the
    tooltip "Can't talk here".
  - A granted member gets a small marker, with "Talk granted" plus the time left in the
    tooltip.
  - A pending request shows a raised-hand icon, with the request message in the tooltip.
- **Your own controls:**
  - When you're in a channel without talk power, the voice toolbar shows a "Request to talk"
    button that becomes "Cancel request" while one is pending. An optional message can be
    added in a small popover.
  - The mic shows as held. `web-voice.ts` treats `canTalk === false` like `adminMuted` for
    sending.
- **Member context menu (`MemberMenu.svelte`):** shown when the viewer has `grantTalkPower` in
  that channel and the target lacks role talk power there:
  - "Grant talk power" submenu: Until they leave, 5 minutes, 15 minutes, 1 hour.
  - "Revoke talk power" when a grant is active.
  - "Dismiss request" when a request is pending.
- **Moderator notice:** when a talk request arrives in the channel you're in and you can
  grant it, play the existing notification sound and show a toast with Grant / Dismiss
  actions.
- **Settings:**
  - A "Talk power" number field in the role editor.
  - A "Needed talk power" number field in the channel editor.
- i18n strings for all of the above.

### Tests

- Integration test (`backend/tests/integration/talk-power.test.ts`):
  - A member below the bar can't create an audio send transport.
  - A request shows up for others.
  - A grant allows sending.
  - Revoking, leaving, and expiry each end the grant (expiry using a short duration or a
    tick hook).
  - Raising a channel's bar while someone is talking stops them.
  - Role talk power is the max across multiple roles.
  - Owner bypass.
  - Permission and subordinate checks on grant.
- Update frontend e2e tests where labels change (rebuild the frontend first).

## Left to the builder

- Icon choices, exact toast wording, and the layout of the role and channel settings fields.
- How the tick hooks expiry (a per-grant timer or a scan in the tick), as long as it ends
  within a few seconds.
- Whether `canTalk` on member payloads is computed per broadcast or cached on the peer and
  refreshed during `recheck`.
