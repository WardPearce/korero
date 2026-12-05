# Talk Power Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** TeamSpeak-style talk power. Channels have a needed talk power and roles have a talk power. Moderators can grant temporary talk, and members can request to talk.

**Architecture:** The talk power numbers live in the database (`roles.talk_power`, `channels.needed_talk_power`) and are loaded into `Permissions` and `ChannelCatalog`. Grants and requests live in memory on `Peer`, like `placedChannelId` / `placementMuted`. `hub.canSpeak` gains the talk power check, so audio, screen, camera and whisper gating follow automatically. The member payload exposes `canTalk`, `talkGranted` and `talkRequest`, and the frontend renders them.

**Tech Stack:** Bun, Elysia, drizzle-orm/SQLite, mediasoup (backend); TypeScript SDK; SvelteKit 5 + bits-ui context menus (frontend).

**Spec:** `docs/superpowers/specs/2026-12-05-talk-power-design.md`

## Global Constraints

- `talkPower` and `neededTalkPower` are integers from 0 to 1000. Both default to 0.
- Built-in role defaults: Guest 0, Member 0, Moderator 50, Administrator 75, Owner 100.
- Owner always passes the talk power check.
- Speaking = existing `canSpeak` (placement or `speak`) **and** talk power check.
- A grant applies only to the channel the target is in when granted. `leave()` clears both the grant and the request.
- New permission `grantTalkPower` is channel-scoped. By default it is on for Moderator, Administrator and Owner. Each grant, revoke or dismiss also needs `requireSubordinate`.
- Request message is at most 100 characters. Request rate limit: 6 per minute per account (like `pokeRate`).
- `talk.grant.expiresInSeconds`: `int(1, 86400)` or null/omitted (= until they leave). The UI offers only 5 min, 15 min, 1 hr and "until they leave". The wider protocol range exists so tests don't have to wait (builder's call, within the spec).
- Expiry must land within ~1–2 s: check it in the per-second tick, not the once-a-minute prune.
- Capability flag `talkPower: true` in the server features list (`backend/src/http/routes/server.ts`, next to `typingIndicators: true`).
- Audit actions: `talk.granted`, `talk.revoked`, and `talk.request_dismissed`.
- After editing `sdk/src`, run `bun install` in `frontend`. Rebuild the frontend before `test:e2e:frontend`.

## Review Focus

1. **A grant expires or is revoked while the person is talking:** their audio producer must stop server-side. Hiding it in the UI is not enough. Task 3 tests that `media.producer.create` fails after revoke. Task 2 tests that `recheck` stops sending.
2. **A channel's bar is raised while someone is screen sharing or on camera:** the screen and camera stop, because `recheck` runs through `canSpeak`. Covered in Task 2 by asserting `canShareScreen: false` after the bar is raised.
3. **Someone requests to talk, then leaves or disconnects:** the hand disappears for others (`talkRequest: null` in the `channel.member` broadcast). Tested in Task 3.
4. **Reconnecting (a new connection) or the same account's second device:** neither inherits the grant, because grants are per connection. Tested in Task 3 by joining a second device and asserting `canTalk: false` there.
5. **An Administrator (75) in a channel set to 100:** cannot talk unless granted. Only the Owner bypasses. Tested in Task 2.

---

### Task 1: Storage, permission and configuration plumbing

**Files:**
- Create: `backend/src/database/migrations/0034_talk_power.sql` (plus `meta/0034_snapshot.json` and a `_journal.json` entry, via `bun run db:generate` and then hand-appended SQL)
- Modify: `backend/src/database/schema.ts` (the `rolesTable` and `channels` tables)
- Modify: `backend/src/database/index.ts` (`permissions`, `channelPermissions`, `defaultPermissions` for Moderator)
- Modify: `backend/src/realtime/permissions.ts` (load and store role talk power; `definition()`; `addCustomRole`/`updateRole`)
- Modify: `backend/src/realtime/services/roles.ts` (`createRole`, `editRole`, `RoleChanges`)
- Modify: `backend/src/http/routes/admin.ts`, plus `httpBodies.roleCreate`/`roleEdit` in `backend/src/protocol/index.ts`
- Modify: `backend/src/realtime/services/channels.ts` and `channelDetails` in `backend/src/protocol/index.ts`
- Modify: `backend/src/realtime/snapshot.ts` (`describeChannel`)
- Modify: the `Channel` type wherever it is declared (catalog/types)
- Test: `backend/tests/integration/talk-power.test.ts`

**Interfaces:**
- Produces:
  - `Permissions.talkPower(role: Role): number`
  - `Permissions.accountTalkPower(account: Holder): number`, the max over held roles, or 0 when none are held
  - `definition(id)` includes `talkPower: number`
  - `Channel.neededTalkPower: number`
  - Snapshot channel entries include `neededTalkPower` and `canGrantTalk: boolean` (`allowed("grantTalkPower", channel)`)
  - `RoleChanges.talkPower?: number`, and `createRole(..., talkPower = 0)`
- Migration SQL, appended after the generated `ALTER TABLE`s:
  ```sql
  UPDATE `roles` SET `talk_power` = 50 WHERE `id` = '00000000-0000-4000-8000-000000000102';
  UPDATE `roles` SET `talk_power` = 75 WHERE `id` = '00000000-0000-4000-8000-000000000103';
  UPDATE `roles` SET `talk_power` = 100 WHERE `id` = '00000000-0000-4000-8000-000000000104';
  INSERT OR IGNORE INTO `permissions` (`name`) VALUES ('grantTalkPower');
  INSERT OR IGNORE INTO `role_permissions` (`role`, `permission`) SELECT `role`, 'grantTalkPower' FROM `role_permissions` WHERE `permission` = 'mute';
  ```
  Also check how fresh databases seed built-in roles. If seeding lives in code rather than migrations, set the same defaults there.

- [ ] **Step 1: Write failing tests** in `talk-power.test.ts`, using the `fixture()` / `server.owner()` / `server.ws()` pattern from `pokes.test.ts`:
  - `"roles and channels carry talk power"`:
    - In `state.get`, the Lobby has `neededTalkPower: 0`.
    - `channel.edit { channelId, neededTalkPower: 40 }` by the owner makes the channel report 40.
    - `neededTalkPower: 1001` is rejected with `INVALID_REQUEST`.
    - PATCH `/api/v1/admin/roles/definition { id: roleIds.Moderator, talkPower: 60 }`, then GET the account listing: the Moderator's `builtInRoles` entry has `talkPower: 60`.
    - A newly created custom role has `talkPower: 0` unless one is given.
  - `"moderators can grant talk power by default"`: the Moderator definition's `permissions` contains `"grantTalkPower"`, and a channel snapshot for a moderator has `canGrantTalk: true`.
- [ ] **Step 2: Run** `cd backend && bun test tests/integration/talk-power.test.ts`. Expected: FAIL (unknown property / missing field).
- [ ] **Step 3: Implement** the schema columns, the migration, and the permission list entries.
  - `grantTalkPower` goes in `permissions` and `channelPermissions`, not `memberPermissions`. Add it to Moderator's defaults.
  - Add `talkPower: optional(int(0, 1000))` to the role bodies and `neededTalkPower: optional(int(0, 1000))` to `channelDetails`.
  - Editing a role's `talkPower` follows the same authorization as `mentionable`.
  - Editing `neededTalkPower` follows the existing `editChannels` authorization.
  - Audit details: include `talkPower` / `previousTalkPower` in role audits, matching the `mentionable` style.
  - Call `hub.recheckAll()` after both kinds of edit; `channels.ts` and `roles.ts` already do this.
- [ ] **Step 4: Run** `bun test tests/integration/talk-power.test.ts && bun run check`. Expected: PASS, with no type errors.
- [ ] **Step 5: Run the full backend suite** with `bun run test`. Expected: PASS. Update any snapshot-shape assertions that list exact channel or role keys.
- [ ] **Step 6: Commit** with the message `feat: store talk power on roles and channels`.

### Task 2: Talk power gates speaking

**Files:**
- Modify: `backend/src/realtime/types.ts` (`Peer`: `talkGrant`, `talkRequest`, as specified in the spec)
- Modify: `backend/src/realtime/index.ts:124` (initialize both to `null`)
- Modify: `backend/src/realtime/hub.ts` (`canSpeak`, `canWhisper`, `member`, `leave`)
- Test: `backend/tests/integration/talk-power.test.ts`

**Interfaces:**
- Consumes: `Permissions.accountTalkPower`, `Channel.neededTalkPower`
- Produces:
  - `hub.hasTalkPower(peer: Peer, channel: Channel): boolean`, which is true if the account holds Owner, OR `peer.talkGrant?.channelId === channel.id`, OR `accountTalkPower >= channel.neededTalkPower`
  - `hub.canSpeak` = existing check `&& hasTalkPower`
  - `canWhisper` additionally requires `accountTalkPower(account) >= target.neededTalkPower` (or Owner). Grants are ignored here.
  - `member(peer)` adds:
    - `canTalk`: `peer.channelId ? hasTalkPower(peer, channel) : true`
    - `talkGranted`: `peer.talkGrant ? { expiresAt } : null`
    - `talkRequest`: `peer.talkRequest`

- [ ] **Step 1: Write failing tests:**
  - `"members below the channel's talk power cannot send"`:
    - The owner creates channel C with `neededTalkPower: 10`. A Member joins.
    - The Member's own member entry has `canTalk: false`.
    - `media.producer.create` for audio rejects with `FORBIDDEN`. Use the transport + codec pattern from `application.test.ts:494-499`.
    - The snapshot has `canShareScreen: false`.
  - `"raising the bar stops a speaker"`:
    - In C at 0, the Member creates an audio producer successfully.
    - The owner edits C to 10.
    - The Member's `channel.userChanged` arrives with `canTalk: false`, and a second `media.producer.create` fails.
  - `"talk power is the highest held role"`:
    - Make a custom role with talkPower 20 and add it to the Member.
    - In C at 20, `canTalk` is true. At 21 it is false.
  - `"only the owner bypasses talk power"`:
    - In C at 100, an Administrator has `canTalk: false`. The owner has `canTalk: true`.
- [ ] **Step 2: Run the tests.** Expected: FAIL.
- [ ] **Step 3: Implement** the Peer fields, `hasTalkPower`, the `canSpeak` and `canWhisper` changes, and the new member fields.
  - `leave()` sets `talkGrant` and `talkRequest` to `null`.
  - Make sure a role or channel change triggers `memberChanged` for every peer in a channel, so `canTalk` updates for observers. Add this to `recheckAll` if `recheck` doesn't already broadcast.
- [ ] **Step 4: Run** `bun test tests/integration/talk-power.test.ts && bun run check`. Expected: PASS.
- [ ] **Step 5: Run** `bun run test`. Expected: PASS. Existing member-shape assertions may need the new fields.
- [ ] **Step 6: Commit** with the message `feat: require talk power to speak`.

### Task 3: Requests, grants, revokes and expiry

**Files:**
- Create: `backend/src/realtime/services/talk-power.ts` (class `TalkPower`, constructed like `Moderation`)
- Modify: `backend/src/protocol/index.ts` (payloads)
- Modify: `backend/src/realtime/requests.ts` (dispatch)
- Modify: `backend/src/realtime/index.ts` (call `talkPower.expire(now)` every tick)
- Modify: `backend/src/http/routes/server.ts` (feature flag `talkPower: true`)
- Test: `backend/tests/integration/talk-power.test.ts`

**Interfaces:**
- Consumes: `Peer.talkGrant`/`talkRequest`, `hub.hasTalkPower`, `hub.memberChanged`, `hub.recheck`, and `moderation.voiceTarget`-style target lookup (reuse it or extract it)
- Produces these protocol payloads:
  - `"talk.request": object({ message: optional(text(100, 0)) })`
  - `"talk.cancelRequest": empty`
  - `"talk.grant": object({ connectionId: id, expiresInSeconds: optional(nullable(int(1, 86400))) })`
  - `"talk.revoke": object({ connectionId: id })`
  - `"talk.dismissRequest": object({ connectionId: id })`
  - Every reply is `{}`.
- Produces these `TalkPower` methods:
  - `request(peer, message?)`: requires a channel, `speak` in it, and not `hasTalkPower`; otherwise `FORBIDDEN`. Rate-limited with `new RateLimit(6)`. Trims the message, and stores `requestedAt = Date.now()`.
  - `cancelRequest(peer)`
  - `grant(actor, connectionId, expiresInSeconds?)`: target in a channel; `require(actor, "grantTalkPower", channel)`; `requireSubordinate`. Sets `talkGrant = { channelId, expiresAt, actorId }` and clears `talkRequest`.
  - `revoke(actor, connectionId)` and `dismiss(actor, connectionId)`: same checks. `revoke` clears the grant, then calls `hub.recheck(target)`.
  - `expire(now)`: clears grants with `expiresAt <= now`, then calls `recheck` and `memberChanged` for each.
  - Every mutation ends with `hub.memberChanged(target)`.

- [ ] **Step 1: Write failing tests:**
  - `"members can request to talk and moderators can grant it"`:
    - The Member in C (bar 10) sends `talk.request { message: "  question  " }`.
    - The Moderator in C receives `channel.userChanged` with `talkRequest.message === "question"`.
    - The Moderator sends `talk.grant`. The Member sees `canTalk: true`, `talkGranted: { expiresAt: null }`, `talkRequest: null`, and audio produce succeeds.
    - `talk.request` while already able to talk → `FORBIDDEN`.
    - A 101-character message → `INVALID_REQUEST`.
  - `"revoking stops the speaker"`:
    - After the grant, `talk.revoke` → `canTalk: false`, and a new producer create fails.
  - `"grants and requests end when leaving"`:
    - Grant, leave C, rejoin C → `canTalk: false`.
    - Request, then `channel.leave` → an observer sees the member leave. After rejoining, `talkRequest: null`.
  - `"grants are per connection"`:
    - The Member's second device joins C after the first device was granted → `canTalk: false` on the second device.
  - `"timed grants expire"`:
    - `talk.grant { expiresInSeconds: 1 }`. Within 3 s (`until`), `canTalk` returns to `false`.
  - `"granting needs grantTalkPower and rank"`:
    - A plain Member's `talk.grant` → `FORBIDDEN`.
    - A Moderator granting to the owner → `FORBIDDEN`.
    - A channel override denying `grantTalkPower` for Moderator in C → `FORBIDDEN`.
  - `"request rate limit"`:
    - A 7th request within a minute → `RATE_LIMITED`.
  - The audit log (`admin.audit`) contains `talk.granted` and `talk.revoked`.
- [ ] **Step 2: Run the tests.** Expected: FAIL.
- [ ] **Step 3: Implement** the `TalkPower` service, the payloads, the request dispatch, the tick call, and the feature flag.
- [ ] **Step 4: Run** `bun test tests/integration/talk-power.test.ts && bun run check`. Expected: PASS.
- [ ] **Step 5: Run** `bun run test`. Expected: PASS.
- [ ] **Step 6: Commit** with the message `feat: talk requests and temporary talk grants`.

### Task 4: Protocol docs, schema and SDK

**Files:**
- Modify: `docs/protocol.md` (new requests; member, channel and role fields; feature flag; audit actions)
- Regenerate: `docs/protocol-v2.schema.json` via `bun scripts/protocol-schema.ts` (check the script header for the exact invocation)
- Modify: `sdk/src/types.ts`
  - `Member`: `canTalk: boolean; talkGranted: { expiresAt: number | null } | null; talkRequest: { message: string; requestedAt: number } | null`
  - Channel: `neededTalkPower: number; canGrantTalk: boolean`
  - Role definition: `talkPower: number`
  - Action union: the five `talk.*` kinds with the payloads above
  - Feature flag: `talkPower?: boolean`
- Modify: `sdk/src/session.ts` if it has typed convenience methods for comparable actions (e.g. mute). Otherwise the action union is enough.

- [ ] **Step 1: Make the edits, then run** `cd sdk && bun run check && bun test`. Expected: PASS.
- [ ] **Step 2: Run** `cd frontend && bun install`. Expected: the SDK copy refreshes.
- [ ] **Step 3: Run the protocol schema script** and check that `git diff docs/protocol-v2.schema.json` shows the `talk.*` entries.
- [ ] **Step 4: Commit** with the message `docs: document talk power protocol; sdk types`.

### Task 5: Frontend

**Files:**
- Modify: `frontend/src/lib/components/server/ChannelMember.svelte`
  - icon for `canTalk === false`
  - grant marker with time left
  - raised-hand icon with the request message in the tooltip (lucide `Hand`)
- Modify: `frontend/src/lib/components/server/MemberMenu.svelte`
  - Shown when the channel's `canGrantTalk` is true, `outranks(...)` is true, and the target isn't the viewer:
    - "Grant talk power" submenu with Until they leave / 5 minutes / 15 minutes / 1 hour (null/300/900/3600). Shown when `!member.canTalk`.
    - "Revoke talk power" when `member.talkGranted`.
    - "Dismiss request" when `member.talkRequest`.
- Modify: `frontend/src/lib/components/media/VoiceToolbar.svelte`
  - When the own member has `canTalk === false` and the channel allows `speak`: a "Request to talk" button with an optional-message popover (max 100). It becomes "Cancel request" while `talkRequest` is set.
  - `micMuted` includes `canTalk === false`.
- Modify: `frontend/src/lib/media/web-voice.ts:169-171` so that `send` also requires `member.canTalk !== false`
- Modify: `frontend/src/routes/+layout.svelte`
  - When a `talkRequest` appears on a member in your channel and that channel has `canGrantTalk`, play the existing notification sound and show a toast with Grant (until they leave) / Dismiss.
  - Exclude `canTalk === false` in the own-mic checks around lines 953–976 and 1400.
- Modify: `frontend/src/lib/components/server/ServerAdministration.svelte` (a "Talk power" number input, 0–1000, in the role editor, diffed like `mentionable`)
- Modify: `frontend/src/lib/components/server/ChannelForm.svelte` ("Needed talk power" number input, 0–1000, shown when `canEdit`)
- Modify: `frontend/src/lib/permissions.ts`: label for `grantTalkPower`, added to the `moderation` channel group
- Modify: `frontend/src/lib/i18n/locales/en.json` (all new strings; other locales fall back if that's the project convention, so check how the last feature handled them)
- Gate all talk UI on the server's `talkPower` feature flag.

- [ ] **Step 1: Implement** the components. Use the svelte-file-editor agent/autofixer for every `.svelte` file.
- [ ] **Step 2: Run** `cd frontend && bun run check`. Expected: 0 errors.
- [ ] **Step 3: Rebuild the frontend, then run** `cd backend && bun run test:e2e:frontend`. Expected: PASS. Update e2e label expectations if menus changed. If the older-history check fails, rerun it once, since it's a known flake.
- [ ] **Step 4: Manually check** with the `run` skill:
  - Owner sets the Lobby bar to 10. A Member sees a held mic and "Request to talk".
  - A Moderator sees the hand and toast, grants for 5 minutes, and the Member can speak.
  - Revoke and the Member is held again.
- [ ] **Step 5: Commit** with the message `feat: talk power UI`.

### Task 6: Final verification

- [ ] **Step 1: Run** `cd backend && bun run check && bun run test`, `cd sdk && bun run check && bun test`, and `cd frontend && bun run check`. Expected: all PASS.
- [ ] **Step 2: Commit** the spec and plan docs if they aren't committed yet: `git add docs/superpowers && git commit -m "docs: talk power design and plan"`.
