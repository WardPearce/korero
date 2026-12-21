# Protocol v2

Signalling uses HTTPS and text JSON WebSocket frames. Media uses standard WebRTC
ICE, DTLS-SRTP, RTP and RTCP. The HTTPS and WebSocket APIs may be implemented in any
language. [Authentication](authentication.md) defines credential semantics.
[Server identity](server-identity.md) defines certificate validation and pinning.

All times are Unix milliseconds. Durations whose names end in `Seconds` are seconds.
Object IDs are opaque lowercase UUID-formatted strings. Clients generate direct
message IDs and use a positive integer request ID in each WebSocket envelope. Clients should
preserve unknown fields in extensible media data and ignore unknown events.
Request schemas are available as [JSON Schema](protocol-v2.schema.json). References
such as `#/$defs/websocketRequest` select individual schemas.

Version 2 references roles by ID. Every role, including the five built-in roles, has a
stable UUID, and its name is an editable label. Requests, responses, events, snapshots
and stored message HTML carry role IDs, and the snapshot's `roles` catalog maps each ID
to its current name. Servers that list only version 1 in `protocolVersions` predate role
IDs, so version 2 clients should ask the user to update the server. The HTTP paths keep
their `/api/v1` prefix, and the WebSocket envelope's outer `version` stays 1.

## HTTP

Set `Content-Type: application/json` on requests with a body. Authenticated routes
require `Authorization: Bearer <accessToken>`. Error responses carry
`{"error":{"code":"AUTH_FAILED","message":"Authentication failed"}}`. Use the error
code for control flow. Error prose may change. Successful writes use 200 or 201.
A credential-bearing response carries `Cache-Control: no-store`.

| Method and path | Auth | Input | Successful result |
| --- | --- | --- | --- |
| GET `/health` | Public | — | `{status:"ok"}` |
| GET `/ready` | Public | — | `{status:"ready"}`, or 503 with `{status:"unavailable"}` |
| GET `/api/v1/server/info` | Public | — | `serverId, name, version, protocolVersions, registration, setupRequired, ownerRecovery?, passwordRequired, invitationPasswordBypass, serverAdministration, bannerImageUrl, richChat?, maxWebSocketBytes?, profilePictures?, customEmojis?, customEmojiLimits?, voiceE2ee?, fingerprint?` |
| GET `/api/v1/server/capabilities` | Optional | — | `protocolVersions, websocketPath, audio, targetAudioBitrate, heartbeatSeconds, maxWebSocketBytes, udp, tcp, textPersistence, iceServers?` |
| POST `/api/v1/auth/identity/challenge` | Public | `operation, publicKey, deviceName, origin` | Single-use challenge |
| POST `/api/v1/auth/work` | Public | — | `{challenge}`, a signed [ALTCHA](https://altcha.org) PBKDF2/SHA-256 proof-of-work challenge, or `null` when `authentication.registration_work` is 0. Valid for 10 minutes. |
| POST `/api/v1/auth/identity/login` | Signed login challenge and configured server password for accounts created without an invitation | `id, signature, password?` | Account and new session |
| POST `/api/v1/admin/bootstrap` | Setup token, signed bootstrap challenge, and server password when configured | `token, displayName, deviceName, identity, password?` | Account and session |
| POST `/api/v1/auth/register` | Signed registration challenge, registration policy, server password when configured for registration without an invitation, and a solved work challenge unless the server turned that off | `displayName, deviceName, identity, invitation?, password?, work?` where `work` is `{challenge, solution}` and each solved challenge is accepted once | Account and session |
| POST `/api/v1/auth/refresh` | Refresh token in body | `refreshToken` | Rotated session credentials |
| POST `/api/v1/auth/logout` | Access token | — | `{}` |
| POST `/api/v1/auth/logout-all` | Access token | — | `{}` |
| POST `/api/v1/auth/identity/delete` | Signed `delete` identity challenge; no server password, and works while banned | `id, signature` | `{}`. Deletes the identity's account as `DELETE /api/v1/account` does. A banned account keeps only its row, renamed and listed with `deleted: true`, its identity and its ban; unbanning or the ban expiring removes it. `404` for an unknown identity. |
| POST `/api/v1/auth/connection-ticket` | Access token | — | `{ticket, expiresAt}` |
| POST `/api/v1/hosted-account/register` | Hosted registration policy | `username, credential, encryptedData` | `{revision}` |
| POST `/api/v1/hosted-account/login` | Hosted credential in body | `username, credential` | `{revision, encryptedData}` |
| POST `/api/v1/hosted-account/update` | Hosted credential in body | `username, credential, revision, encryptedData` | `{revision}` |
| POST `/api/v1/hosted-account/delete` | Hosted credential in body | `username, credential` | `{}`; deletes the account and its encrypted data |
| POST `/api/v1/hosted-account/recovery/setup` | Hosted credential in body | `username, credential, recoveryCredential, wrappedKey` | `{}` |
| POST `/api/v1/hosted-account/recovery/read` | Recovery credential in body | `username, recoveryCredential` | `{revision, encryptedData, wrappedKey}` |
| POST `/api/v1/hosted-account/recovery/reset` | Recovery credential in body | `username, recoveryCredential, newCredential, revision, encryptedData` | `{revision}` |
| GET `/api/v1/connections/:id` | Access token for the same session or a viewer with access to the member’s channel | — | `{displayName, channelName, connectedSeconds, latencyMs}` |
| GET `/api/v1/account` | Access token | — | Account |
| PATCH `/api/v1/account` | Access token | `displayName` | Account |
| DELETE `/api/v1/account` | Access token | — | `{}`. Deletes the account, its sessions, the channel and direct messages it sent or was sent, and the invitations it created, then closes its connections. Banned accounts use `/api/v1/auth/identity/delete` instead. `409 CONFLICT` for the only Owner. Bans and server mutes the account applied stay in force without an actor. |
| PATCH `/api/v1/account/picture` | Access token | `data`, a base64 PNG or `null` to remove the picture | `{avatarId}` |
| GET `/api/v1/account/picture/:accountId` | Access token | — | `{avatarId, data}`, with both fields null when there is no picture |
| POST `/api/v1/emojis` | `manageEmojis` | `kind` (`emoji` or `sticker`), `name`, `data` as base64 PNG, GIF or WebP | Custom emoji |
| GET `/api/v1/emojis` | Access token | — | `{customEmojis}`, the whole catalog |
| GET `/api/v1/emojis/:id` | Access token | — | `{mime, data}` |
| GET `/api/v1/account/sessions` | Access token | — | Array of active sessions for the caller’s account with `id, deviceName, createdAt, lastActive, expiresAt, current`. `current` is true for the session that authenticated the request. |
| POST `/api/v1/chat/attachments` | Access token and matching connection | `connectionId, channelId, text, html?, replyTo?, mentions?, files` with 1–10 `{name, data}` | `{messageId}` |
| GET `/api/v1/chat/attachments/:messageId` | Access token and matching connection | Query `connectionId`, `index?` (the file's position in the message, default 0) | `{data}` |
| GET `/api/v1/chat/link-preview` | Access token; `404` when `messaging.link_previews` is off | Query `url`, an `http` or `https` URL on its default port | `{preview}`: `url, kind` (`page`, `image`, `video` or `post`), `title, description, siteName, image, themeColor, author, publishedAt, icon, video, post`, each nullable, and `largeImage`, or `null` when the page has nothing to show |
| GET `/api/v1/chat/link-preview/image` | Access token; `404` when `messaging.link_previews` is off | Query `url`, an `http` or `https` URL on its default port | `{mime, data}`: a PNG, JPEG, GIF, WebP or AVIF image of at most 4 MiB, base64 encoded; `404` when it cannot be fetched or is not one of those formats |
| DELETE `/api/v1/account/sessions/:id` | Access token | — | `{}` |
| GET `/api/v1/admin/accounts` | `manageRoles` | Query `after?` account ID, `search?` (part of a display name, or the start of an account ID), `role?` role ID, `status?` (`banned` or `active`); each account carries `role`, `roles`, `editable`, `badgeEditable`, `banned` and `bannedUntil` (`null` when permanent or not banned) | `accounts, next, roles, allRoles, canDefineRoles, builtInRoles, customRoles, assignablePermissions, defaultRole, registrationPermissions` |
| POST `/api/v1/admin/accounts/roles` | `manageRoles` | `accountId, role` (role ID) | `{roles}` after adding the role |
| DELETE `/api/v1/admin/accounts/roles` | `manageRoles` | `accountId, role` (role ID) | `{roles}` after removing the role |
| PATCH `/api/v1/admin/badges` | `manageRoles` | `accountId, badge` | `{badge}` |
| POST `/api/v1/admin/roles` | Administrator or Owner | `name, permissions, mentionable?, badgeHidden?, talkPower?` | `{id, name, permissions, mentionable, badgeHidden, talkPower}` |
| PATCH `/api/v1/admin/roles/definition` | Administrator or Owner | `id, name?, permissions?, mentionable?, badgeHidden?, talkPower?` | `{id, name, permissions, mentionable, badgeHidden, talkPower}` |
| DELETE `/api/v1/admin/roles/definition` | Administrator or Owner | `id` | `{}` |
| GET `/api/v1/admin/audit` | `viewAdmin` | Query `before?` audit ID, `actorId?`, `prefix?` event namespace | `{events, next}` |
| GET `/api/v1/admin/metrics` | `viewAdmin` | — | `{sampledAt, connections, bandwidth, storage}`: online users and connections, live RTP bitrates against `media.max_rtp_egress_bitrate`, and bytes used against the message, attachment, hosted-account and custom emoji (with `count` and `countLimit`) storage budgets plus the database file size |
| GET `/api/v1/admin/preferences` | `manageSettings` | — | Server preferences and allowed default roles |
| PATCH `/api/v1/admin/preferences` | `manageSettings` | `motd?, defaultRole?, defaultAudioBitrate?, maxAttachmentMiB?, afkTimeoutMinutes?` | Updated server preferences |
| POST `/api/v1/admin/invitations` | `manageInvitations` | `expiresAt?, expiresInSeconds?, uses?` | `id, token, expiresAt, usesLeft` |
| GET `/api/v1/admin/invitations` | `manageInvitations` | — | `invitations` with non-deleted records |
| PATCH `/api/v1/admin/invitations/:id` | `manageInvitations` | `expiresAt?, usesLeft?` | Updated invitation record |
| DELETE `/api/v1/admin/invitations/:id` | `manageInvitations` | — | `{}` |
| PATCH `/api/v1/admin/banner` | `manageSettings` | `bannerImageUrl` as an HTTPS URL (from `server.image_hosts` when set) or `null` | `{bannerImageUrl}` |
| GET `/api/v1/channels/:id/permissions` | `manageRoles` and `editChannels` | — | `editable, roles` |
| PATCH `/api/v1/channels/:id/permissions` | `manageRoles` and `editChannels` | `changes`, 1–512 entries of `role` (role ID), `permission, allow` | `editable, roles` after the changes |
| PATCH `/api/v1/channels/order` | `editChannels` | `channelId, targetId, placement` as `before`, `after`, or `inside`, with optional `parentId` | `{}` |
| GET `/api/v1/admin/password` | `manageSettings` | — | `{passwordRequired, passwordLocked}` |
| PATCH `/api/v1/admin/password` | `manageSettings` when `VOICE_SERVER_PASSWORD` is unset | `password` or `null` to remove it | `{passwordRequired}` |

An Account object has `id, displayName, role, roles, createdAt, badge`. `roles` lists the ID of every
role the account holds, highest rank first, and `role` is the first of them (the display role). Session responses have
`sessionId, accessToken, refreshToken, accessExpiresAt, refreshExpiresAt` at the top
level alongside `account` for sign-in and account creation. Session listings
contain no token values. The capability response supplies ICE server settings
only to authenticated callers. Native requests may omit the Origin header.
Cross-origin browser requests require an exact match in `server.origins`.

Servers advertising `extendedServerAdministration` support server preferences,
role deletion, and HTTP audit history. Audit events are returned newest first,
with up to 100 entries. Pass `next` as `before` to continue with the same
filters. Entries include `id, action, createdAt, actorId, actorName, targetId,
targetName, details`. The log records account activity, connections, channel
membership, moderation, and administrative changes. It stores event metadata,
excluding credentials, message contents, and voice data.

Preferences apply live. Set `motd` to an empty string to clear the message.
Set `defaultAudioBitrate` to null to use the configured server value. The
`VOICE_MEDIA_TARGET_AUDIO_BITRATE` environment variable locks that default.
Changing `defaultRole` also requires `manageRoles` and affects new registrations.
Guest, Member, and custom roles are eligible if their server grants and channel
allows are within `registrationPermissions`. The current registration role can
receive grants only within that list. A custom role can be deleted after it is
unassigned from all accounts and replaced as the default, if selected.

Administrators and the Owner can update the grants for Guest, Member, Moderator,
and custom roles through `PATCH /api/v1/admin/roles/definition`. Each `builtInRoles`
entry has `id, name, permissions, mentionable, badgeHidden, talkPower, editable, renamable, defaultPermissions`,
and each `customRoles` entry has `id, name, permissions, mentionable, badgeHidden, talkPower, renamable`.
`roles` and `allRoles` in the account listing, `role` and `roles` on each account,
`defaultRole`, and `defaultRoles` in server preferences are role IDs. Create a role with
its `name`; edit or delete it by `id`. Omitted edit fields keep their current value. Role grants apply to
connected accounts immediately and trigger `state.invalidated`.
`mentionable` controls whether channel messages may mention the role. Every role starts
unmentionable, Administrator and Owner cannot be made mentionable, and omitting the field
keeps the current setting. Snapshots list the current set as `mentionableRoles`.
Sending `name` to the edit endpoint renames the role. The Owner may rename every role,
including Owner. Other administrators may rename roles they manage. A rename changes only
the label, never which grants are editable. Names are 1–80 characters without `/` or control
characters, and must be unique ignoring case, or the request fails with `CONFLICT`.
Renames are audited as `role.renamed` with `details.previousName` and `details.name`, and
trigger `state.invalidated`.
`badgeHidden` ("Do not display") asks clients to leave the role out of member badges and
show the member's highest held role that is not hidden instead. Hidden roles are still listed
wherever a client shows a member's full set of roles. Every role starts displayed.
Changing it follows the rename rule: the Owner may change any role, and other
administrators may change roles they manage. Changes are audited as `role.display_changed`,
and the snapshot `roles` catalog carries `badgeHidden` for every role.
`talkPower` (0–1000) is covered under [Talk power](#talk-power). Any role ranked below the
caller may have it changed, including built-in roles whose grants are fixed. Changes are
audited as `role.talk_power_changed` and apply to connected members immediately.

An account holds 1–25 roles and always keeps Guest or Member. New accounts receive the
registration default role. When that is a custom role they also receive Guest, and the
Owner also holds Member. Permissions combine across held roles:

1. Holding Owner allows everything.
2. In a channel, the server walks from that channel up through its parents. At the first
   level where any held role has an override, an allow from any role wins. Otherwise a
   deny there denies.
3. Without a channel override, a permission is allowed when any held role grants it.

A channel deny on one role therefore overrides a server-wide grant from another. For
example, a Moderator also holds Member, so a channel that denies `Member` `join` needs an
explicit `Moderator` allow to keep admitting Moderators. Upgrading writes these allows for
existing channels.

An account ranks as its highest-ranked role. Adding or removing a role requires
`manageRoles`, a higher rank than the account and than the role, and the role’s
server-wide and effective channel permissions. Removing the last of Guest and Member,
or adding a 26th role, fails with `CONFLICT`. Repeating a change has no effect.
Changes are audited as `role.added` and `role.removed` with `details.role` and
`details.roles`. Connected peers are re-checked at once and receive `state.invalidated`.
Editing or deleting a role requires a higher rank and the role’s existing grants.
New role grants must stay within the actor’s permissions at every scope where they apply.
Custom roles share a rank between Moderator and Administrator. Channel ordering
requires server-wide `editChannels` and `join` in both the source and target channels.
`inside` appends the moved channel and its subtree to the target's children. `before`
and `after` order siblings. To use either across levels, send the target's `parentId`,
using `null` for the top level. Reparenting also requires `join` in the old and new
parent channels where they exist. Invitation expiration can use either a future Unix
timestamp in milliseconds or a lifetime in seconds. Omitting both leaves the
invitation without an expiration. Omitting `uses` allows unlimited registrations.
Invitation updates leave omitted fields as they are and use `null` to remove an
expiry or use limit. Setting `usesLeft` replaces the number of remaining uses.
Invitation listings and update responses contain metadata only. When
`invitationPasswordBypass` is advertised, a valid invite satisfies the shared
password requirement for account creation. An account created with an invitation
can later sign in using proof of the same identity. Invitation expiry, deletion,
and use limits apply to new registrations. The server password is read-only in the
API when the host sets `VOICE_SERVER_PASSWORD`.

For `login`, `register`, `bootstrap`, or `delete`, request a challenge for the raw 32-byte
Ed25519 public key encoded in base64url without padding. Verify the returned server
ID, origin, operation, key, device name, and empty binding. Sign the UTF-8 bytes of
the compact JSON array below with the private key. `id` is the challenge nonce and
`expiresAt` is in Unix milliseconds.

```text
["korero-identity-v1", serverId, origin, operation, id, publicKey, "", deviceName, expiresAt]
```

Encode the signature as base64url without padding. Send `{id, signature}` to the
login endpoint or as `identity` in the enrollment request. Login challenges echo
the requested origin. After verifying the signature, the server checks that it
matches the enrolled origin. A valid login proof for an unregistered key returns
`NOT_FOUND`.

## WebSocket connection and envelopes

1. Check that discovery lists version 2. Obtain a fresh ticket through the HTTP API.
2. Open `wss://<host>:<port>/api/v1/ws` with the same certificate trust decision.
3. Within five seconds send the authentication request. The outer version identifies
   the handshake format and `versions` lists the versions the client can use.
4. On success the response contains an authoritative snapshot. Join a channel
   explicitly. Send `heartbeat` every 25 seconds, or keep the connection active with
   other requests. The idle timeout is 60 seconds.
5. After disconnect, obtain a new ticket, reconnect, join again, and recreate media.
   `state.get` recovers a snapshot whenever an event is missed or state is invalidated.

```json
{"version":1,"id":1,"type":"connection.authenticate","payload":{"ticket":"<43-character token>","versions":[2]}}
```

A client with encrypted media support offers `features: ["voiceE2ee"]` in
`connection.authenticate` when server info advertises `voiceE2ee: true`. Omit
`features` when either side lacks support.

```json
{"version":1,"id":2,"type":"channel.join","payload":{"channelId":"00000000-0000-4000-8000-000000000001"}}
```

```json
{"version":1,"id":2,"type":"response","success":false,"error":{"code":"FORBIDDEN","message":"Operation not permitted"}}
```

```json
{"version":1,"id":3,"type":"response","success":true,"payload":{}}
```

```json
{"version":1,"type":"channel.changed","payload":{"channelId":null}}
```

Requests use strictly increasing positive integers up to JavaScript's safe-integer
maximum, with a fresh sequence on reconnect. One connection executes requests in order.
Retransmitting an identical retained request ID and JSON object returns the cached
response. Keep member ordering and serialization stable for retries. The server
caches up to 16 completed, validly framed requests within a 256 KiB response budget. A changed or forgotten ID at or
below the high-water mark returns `CONFLICT`. A malformed envelope without a usable
ID receives an error with ID zero if the socket remains writable. A reconnect does
not replay mutations. Reconcile state before retrying operations across connections.

A successful snapshot has `connectionId, account, channelId, channels, totalUsers, presence,
members, serverPermissions, lowerRoles, assignableRoles, bannerImageUrl, canReorderChannels, roles`.
`roles` is the role catalog: every role as `{id, name, mentionable, badgeHidden, builtIn}`,
highest rank first. Every other role field is an ID, so resolve labels through the
catalog and show a neutral label for an ID it does not contain, such as a deleted role
in an old mention.
`totalUsers` counts registered accounts, including offline accounts. Each presence entry
represents one online account, even when that account has multiple connected devices,
and carries its held `roles` (highest rank first) and `badge`.
Extended administration adds `motd` and the effective server `targetAudioBitrate`
in bits per second. Changes to either value trigger `state.invalidated`.
`serverPermissions` combines the grants of every held role. Callers with `manageRoles`
also get `accountsRevision`, which increases whenever any account's roles change. Those
callers receive `state.invalidated` on each change, so they can reload account listings.
`lowerRoles` lists roles below the caller in the server hierarchy. `assignableRoles`
lists roles the caller can assign to a subordinate account. Both hold role IDs. The channel list has
`id, parentId, name, description, position, capacity, temporary, passwordRequired, e2ee, canDeleteMessages, canChat, canAttachFiles, canMute, canMove, canReparent, canDelete, canManagePermissions, neededTalkPower, canGrantTalk`.
`e2ee` is true for channels that require end-to-end encrypted media. Older servers omit it.
`canGrantTalk` reports whether the caller has `grantTalkPower` in the channel.
`canChat` reports whether the caller can read and send the channel's messages, joined or not.
`canAttachFiles` adds the `attachFiles` permission. Clients that find `canChat` missing
are talking to an older server and should only chat in the joined channel.
`canMove` reports whether the caller has the server-wide `move` permission.
`passwordUsed`, present only on password-protected channels, reports whether the caller
has already entered the current password. The server stores this per account, so the
account may then join without the password and move others into the channel. Changing
the channel's password clears it for everyone.
`canBypassPassword`, also present only on password-protected channels, reports whether
the caller holds `bypassChannelPassword` there. Such an account may join, and move
others in, without the password. Administrators and the Owner hold it by default, and
it can be overridden per channel.
`canManagePermissions` reports whether the caller can use the channel permissions endpoints.
Invisible parents are represented as null. Members have `connectionId, accountId,
displayName, role, roles, badge, muted, deafened, adminMuted, adminDeafened, canTalk, talkGranted, talkRequest` and cover the socket's
current channel. A member of an encrypted channel also carries its account identity
as `publicKey`, a base64url Ed25519 public key. Presence entries have
`accountId, displayName, connections`. On servers with `profilePictures`, accounts
and presence entries include a nullable `avatarId` revision. Profile pictures are
limited to 192 KiB and 192 pixels per side. Updating a picture refreshes the
account's presence and invalidates its active sessions' snapshots.

Servers with `customEmojis` in server info also set `customEmojiCatalog: true` in
snapshots, and include the catalog as `customEmojis` when it holds 500 items or fewer.
Otherwise, load it with GET `/api/v1/emojis` or page through `emoji.list`.

Badges are cosmetic text labels of up to 32
characters. The badge endpoint accepts `null` to clear a badge. It only allows edits
to other accounts that rank below the caller, except that the Owner may badge anyone,
themselves included. Changes are recorded in the audit log. Account listings mark each
account with `badgeEditable`.

Oversized frames, a full pending request queue or outbound backpressure may close
the socket. Treat close code 4401 as a need to reauthenticate, 4403 as a kick, and
4429 as a limit. A kicked account cannot authenticate a new connection for 60
seconds; `connection.authenticate` returns `FORBIDDEN` until then. Ticket renewal can extend a session without tearing down media.
A revoked device receives 4401 and its transports are closed.

## Application requests

Use `{}` for an empty payload. Optional fields are indicated by `?`.
Omitted edit fields retain their value. `null` clears nullable parent, capacity,
password or permission-override fields.

| Type | Payload fields | Success payload |
| --- | --- | --- |
| `connection.renew` | `ticket` for the same device | `{expiresAt}` |
| `heartbeat` | — | `{time, sessionExpiresAt}` |
| `state.get` | — | Snapshot |
| `channel.create` | `name, description?, parentId?, position?, capacity?, password?, backgroundImageUrl?, icon?, audioBitrate?, neededTalkPower?, temporary?, e2ee?` | `{channelId, state}` |
| `channel.edit` | `channelId` and editable creation fields other than `temporary` and `e2ee` | `{channelId, state}` |
| `channel.delete` | `channelId` | `{}` |
| `channel.join` | `channelId, password?` | Snapshot |
| `channel.leave` | — | Snapshot |
| `channel.view` | `channelId`, or null to stop | `{}` |
| `channel.move` | `channelId` and either `connectionId` or `connectionIds` | `{}` |
| `presence.set` | `muted?, deafened?, afk?, afkMessage?` | Member |
| `chat.typing` | `channelId` or `accountId` | `{}` |
| `role.add` | `accountId, role` (role ID) | `{roles}` |
| `role.remove` | `accountId, role` (role ID) | `{roles}` |
| `channel.override` | `channelId, role` (role ID), `permission, allow` | `{}` |
| `moderation.mute` | `connectionId, muted` | `{}` |
| `moderation.deafen` | `connectionId, deafened` | `{}` |
| `moderation.afk` | `connectionId` | `{}` |
| `talk.request` | `message?` (up to 100 characters) | `{}` |
| `talk.cancelRequest` | — | `{}` |
| `talk.grant` | `connectionId, expiresInSeconds?` (1–86400, or null) | `{}` |
| `talk.revoke` | `connectionId` | `{}` |
| `talk.dismissRequest` | `connectionId` | `{}` |
| `moderation.kick` | `accountId` | `{}`; also deletes every channel message and stored direct message the account sent |
| `moderation.ban` | `accountId, expiresInSeconds?` | `{}`; also deletes every channel message and stored direct message the account sent |
| `moderation.unban` | `accountId` | `{}` |
| `invitation.create` | `expiresAt?, expiresInSeconds?, uses?` | `{id, token, expiresAt, usesLeft}` |
| `invitation.list` | — | Latest 100 invitation records without tokens or verifiers |
| `invitation.update` | `invitationId, expiresAt?, usesLeft?` | Updated invitation record |
| `invitation.revoke` | `invitationId` | `{}` |
| `server.settings` | `name?` | `{}` |
| `emoji.list` | `after?` custom emoji ID | `{customEmojis, next?}` with up to 500 items ordered by ID. Pass `next` as `after` for the next page |
| `emoji.rename` | `id, name` | Custom emoji (needs `manageEmojis`) |
| `emoji.delete` | `id` | `{}` (needs `manageEmojis`) |
| `admin.diagnostics` | — | Counts, process CPU and memory, worker PID and native resource usage where available |
| `admin.audit` | `before?` audit ID | Latest 100 matching audit records |
| `message.send` | `channelId, text, html?, replyTo?, mentions?: {accounts?, roles?}, stickerId?` | `{messageId}` |
| `message.history` | `channelId, before?, beforeId?` | Up to 100 channel messages, ordered by descending timestamp and ID, within a 240 KiB page budget |
| `message.context` | `channelId, messageId` | Target message and up to 20 stored messages on either side, oldest first |
| `message.pins` | `channelId, before?: {pinnedAt, id}` | `{messages, next}` with up to 50 pinned-message previews, newest pin first |
| `message.pin` | `channelId, messageId, pinned` | `{}` |
| `message.react` | `channelId, messageId, emoji, reacted` | `{}` |
| `message.search` | `channelId, query, before?: {createdAt, id}` | `{messages, next}` with up to 25 matching message previews, newest first |
| `message.edit` | `messageId, text, html?, mentions?` | `{}` |
| `message.delete` | `messageId` | `{}` |
| `direct.peer` | `accountId` | `accountId, displayName, publicKey, ownPublicKey` |
| `direct.block` | `accountId, blocked` | `{}` |
| `direct.contactChallenge` | `accountId, nonce` | `{}` |
| `direct.contactProof` | `nonce, signature` | `{}` |
| `direct.inbox` | — | Up to 50 recent contacts with `accountId, displayName, lastMessageAt` |
| `direct.history` | `accountId, before?: {createdAt, id}` | `{messages, next}` |
| `direct.send` | `accountId, id, nonce, ciphertext, signature` | `{messageId}` |
| `direct.edit` | `accountId, id, nonce, ciphertext, signature` | `{}` |
| `direct.delete` | `accountId, id` | `{}` |
| `direct.poke` | `accountId, message?` | `{}` |

`channel.override` requires `manageRoles`, `editChannels`, and the permission being
changed at server scope. The actor must also rank above the target role and hold
its server-wide grants. In the target channel and every descendant that inherits the
override, the actor needs `join`, the permission being changed, and the target role’s
effective channel permissions.
Moving a channel applies the same role and scope checks before and after the move, in
every affected channel. This includes changes that affect combined roles and inherited
denies that appear or disappear.

Adding or removing an account role also requires the actor to hold, in each channel and at
server scope, every permission the change would newly allow for that account. Removing a
role that carries a channel deny can let the account's other roles' grants apply there.

The channel permissions endpoints need `manageRoles` and `editChannels` at server
scope, plus `join` in the channel. `roles` lists each role below the caller whose
server grants the caller holds, as `id, name, permissions`. `permissions` maps every channel
permission to `allow`, the channel's own override (`true`, `false` or `null`), and
`inherited`, the grant the role would have without that override. `editable` lists
the channel permissions the caller holds at server and channel scope. PATCH applies
`changes` in order with the `channel.override` checks. Changes before a failure stay
applied. `allow: null` removes an override.

`channel.create`, `channel.edit`, and `channel.delete` require the server-wide grants
`createChannels`, `editChannels`, and `removeChannels`, respectively. The Lobby and
channels with children cannot be deleted. Deleting another member’s channel message
requires `deleteChannels` in that channel.

`e2ee` is a boolean set at creation. The client form starts with it on, and
the protocol defaults an omitted value to `false`. Existing channels have it off
after upgrading. Joins, moves and temporary-channel auto-joins into encrypted
channels require the connection to have offered `voiceE2ee` during authentication. An unsupported
target causes the whole move to fail with `E2EE_UNSUPPORTED`. The `e2ee` field
governs voice membership and real-time media. Chat access uses its own permissions.

`channel.move` accepts one connection ID or an array of 1–1024 connection IDs.
The caller needs the server-wide `move` grant. Rank does not matter: anyone with
`move` may move any other account, including the Owner, but not their own. The server checks all
targets and available capacity before moving the group. Duplicate IDs count once.
The caller must also hold `join` in the destination, so it can only move members
where it could go itself. When the destination has a password, the caller must have
entered its current password before or hold `bypassChannelPassword` there. The targets
never need the password.
A target that lacks `join` or `speak` in the destination is still moved, and its
connection is server muted there (`adminMuted: true`). While it stays in that
channel the move stands in for `join` and `speak`; `moderation.mute` with
`muted: false` lifts the mute. The placement and its mute end when the connection
leaves the channel. Other grants, such as `text`, `shareScreen` and `useCamera`,
still come from the member's roles.
Existing channel denials for `createChannels`, `editChannels`, `removeChannels`,
and `move` still apply after an upgrade. Moves honor the denials in both the
source and destination.

Registration and `server.max_users` are host-only settings: change them in TOML or
with `VOICE_SERVER_REGISTRATION` / `VOICE_SERVER_MAX_USERS`, not through `server.settings`.
Server mute and deafen require `mute` at server scope and in the target channel.
They apply to a subordinate account identified by its connection ID and persist
across connections. Server mute blocks producers. Server deafen blocks producers
and consumers independently of self-deafen. Enabling either restriction closes
affected media resources. Clients recreate producers or consumers once allowed.
Changing an existing restriction requires a rank at least as high as the issuer's
current rank. The Owner can change any restriction.
Kicking closes all account connections. Banning also
revokes all device sessions. Temporary rooms are joined on creation and disappear
when empty. Channel chat (send, history, edit, delete and attachments) requires `join`
and `text` permission in that channel, but not membership. A password-protected
channel's chat is only available to its members. Live chat events (`message.created`,
`message.edited`, `message.deleted`) go to the channel's members and to connections
following it with `channel.view`. A connection follows at most one channel this way, in
addition to the one it has joined. A new `channel.view` replaces the previous one.
The server sends `channel.viewEnded` when it drops the subscription because the
connection lost chat access. Send `channel.view` again once `canChat` is true.
Subscribe before requesting history so no message is missed.
History is empty when text persistence is disabled. Current live text still works.
When `messagePins` is true on a channel in the snapshot, anyone who can read its chat
can list its pins and open the surrounding messages. Pass the returned `next`
cursor as `before` to continue listing pins. Each preview has `id, senderId, senderName,
createdAt, pinnedAt, text, attachmentName`. Preview text is capped at 240 characters.
When `messageSearch` is true on a channel in the snapshot, anyone who can read its chat
can search its stored messages with `message.search`. The query is 3 to 100 characters
after trimming surrounding whitespace; shorter queries fail with `INVALID_REQUEST`. It
matches any part of the message text. Every character matches itself, including `%`,
`_`, quotes and backslashes. Letters match regardless of case, but accents must match:
`école` finds `ÉCOLE` but not `ecole`. Each result has `id, senderId, createdAt, text, attachmentName`,
where `text` is up to 240 characters around the first match, with `…` where it was cut.
Results are newest first in the order the server stored them, so messages with the same
`createdAt` keep the order they were sent in. Pages hold up to 25 results. Pass the
returned `next` cursor as `before` for the next page; `next: null` means there are no
more matches. Search has per-account and server-wide rate limits. Use
`message.context` to open a result.
Direct messages are end-to-end encrypted, so clients search them locally.
Pinning and unpinning require `canPinMessages`, which reflects both chat access and
the channel-scoped `pinMessages` permission. Stored message objects include
`pinnedAt` when pinned. Deletion and ordinary message retention also remove the pin.
`replyTo` on `message.send` (and on attachment uploads) names a message in the same channel
that is still in history, or a live message when persistence is disabled. Otherwise the
request fails with `INVALID_REQUEST`. Messages that reply carry `replyTo: {id, senderId,
senderName, text, attachmentName?}` with up to 120 characters of the original, or
`replyTo: {id, missing: true}` once the original is deleted or expires. Edits cannot
change `replyTo`.
`mentions` lists up to 20 account IDs and 5 role IDs. Each account must exist and each
role must be in `mentionableRoles`, or the request fails with `INVALID_REQUEST`.
Duplicates are removed. Messages with mentions carry `mentions: {accounts, roles}`.
Passing `mentions` to `message.edit` replaces them, and `message.edited` then includes
the new `mentions`. On send, the server delivers `message.mentioned` to every connection
of a mentioned account, or of an account holding a mentioned role, that can read the
channel, whether or not it follows the channel. The sender never receives it, and edits
do not send it. In `html`, render a mention as `<span data-mention="account:ID">@Name</span>`
or `<span data-mention="role:ID">@Name</span>`, and keep `@Name` in `text`.
When `messageReactions` is true on a channel in the snapshot, anyone who can read its chat
can toggle a reaction with `message.react`. `emoji` must be a single Unicode emoji
(including ZWJ sequences, flags and skin tones), or `custom:<id>` naming an existing custom
emoji of kind `emoji`. A stored `custom:` reaction keeps its string after the emoji is deleted. A message holds at most 20 distinct
emoji; adding another fails with `LIMIT`. Repeating a change has no effect. Without
persistence the request fails with `CONFLICT`. Stored message objects include
`reactions: [{emoji, count, me}]` in first-reacted order, where `me` reports whether the
reading account reacted. Each change broadcasts `message.reactionsChanged`.
Message objects contain `id, channelId, recipientId, senderId, senderName, createdAt, editedAt, text`
and may include `html` and attachment metadata as `attachments: [{name, size}]`, in upload order.
A sticker message has `stickerId`, empty `text`, and no `html`, mentions or attachments.
It needs the `text` permission and cannot be edited. The ID keeps pointing at the sticker
after it is deleted, so show a placeholder when it is missing from the catalog. Reply, pin and
search previews also carry `stickerId`.
`senderName` is the account's display name and is available for offline senders in stored chat and pin previews. Older servers may omit it.
`editedAt` is null until the sender replaces the message text. Editing keeps the
original ID, `createdAt` and attachment, and broadcasts `message.edited` to members
who can read the channel. Only the sender can edit a channel message. The sender or
a member with `deleteChannels` in that channel can delete it.
With persistence disabled, the server keeps ownership records for the most recent
10,000 live channel text messages in memory for up to one hour to authorize edits
and deletes. The server relays edits without retaining the original or updated text.
When server info advertises `richChat`, clients may send an optional `html`
representation of the same content, up to 32,768 characters. The server strips
markup outside the formatting allowlist (`p, br, strong, b, em, i, u, s, del, code,
pre, blockquote, ul, ol, li, a, span`, with `href` on links to `http(s)` URLs, `start` on
ordered lists, and `data-mention` and `data-emoji` on `span`) before storing or relaying it.
Write a custom emoji as `<span data-emoji="ID">:name:</span>`, and keep `:name:` in `text`.
`data-emoji` must be a lowercase UUID. Show `:name:` when the ID is not in the catalog. Keep `text` as the
plain-text representation: the server drops `html` when its visible text, with character
references decoded and whitespace ignored, differs from `text`, and keeps the message as plain text. `maxWebSocketBytes` caps the UTF-8 request envelope.
Treat received markup as untrusted and render it only
after sanitizing it against a strict formatting allowlist, or display `text`.
Channel message objects have a null `recipientId`.
When the snapshot advertises `messageHistoryCursor: true`, pass the last returned
message's `createdAt` as `before` and its `id` as `beforeId` to fetch the next
older page. A request with just `before` returns messages with strictly older
timestamps. History ends when the server returns an empty array.
Up to 10 files are sent together as one channel message with an optional caption. Use standard
padded base64 for each file's `data`. Download each file by its `index` in `attachments`.
Reply, pin and search previews name the first file as `attachmentName`. Server info and connection snapshots advertise the current
decoded file limit as `maxAttachmentBytes`. Administrators can set `maxAttachmentMiB`
from 1 up to `maxSupportedAttachmentMiB` in `PATCH /api/v1/admin/preferences`.
The default is 4 MiB per file. The supported maximum is the host's attachment storage
budget in whole MiB. Channel and direct uploads share a byte budget sized for one maximum-size
request at the current per-file setting, including base64 expansion and the JSON envelope.
Upload and download both require chat access to the message's channel, as described
above. Uploads also require `attachFiles` permission, reflected by the channel's
`canAttachFiles` field (the snapshot's `canAttachFiles` covers the joined channel). Downloads return encoded data separately from history and events.
Persistent attachments expire and are deleted with their message. In-memory
attachments are available for up to one hour. The in-memory quotas are 8 MiB per
sender and 32 MiB per server by default. A higher file limit raises those caps to
at least one file per sender and four files per server. The quotas count every file in a message. Persistent storage is
limited to 256 MiB per sender and 2 GiB per server by default (hosts can change
`limits.stored_attachment_bytes_per_account` and `limits.stored_attachment_bytes`). By default each account has a
download budget of 240 requests and 128 MiB of decoded file data, refilled over one
minute, and uploads are capped at 120 requests per minute. Hosts can adjust these
with `limits.attachment_downloads_per_minute`,
`limits.attachment_download_bytes_per_minute` and
`limits.attachment_uploads_per_minute`.

Clients ask `GET /api/v1/chat/link-preview` for the metadata of links in channel and
direct messages. The server fetches the page itself, so a client's address is not
revealed by the lookup. A direct message's link is revealed to the server when its
client asks for a preview. The server connects only to publicly routable addresses
and checks every address a host name resolves to, including after redirects. It
follows up to three redirects, gives up after five seconds and reads at most 512 KiB of
the document's head. Results are cached for an hour, and failures for ten minutes.
Each account may make 60 lookups per minute (`limits.link_previews_per_minute`) and wait
on two at once, and `messaging.link_previews = false` turns the endpoint off. The `image`
and `icon` it returns, direct image links, X photos, avatars and video thumbnails, and
YouTube thumbnails load through `GET /api/v1/chat/link-preview/image`, so their
hosts see the server rather than the reader. That endpoint applies the same address checks,
redirect limit and timeout, recognises the image format from its bytes, caches results for
an hour, and allows four times the lookup rate with four requests waiting per account.
The client loads preview videos from their hosts when the reader presses play.
`largeImage` is true when the page's `twitter:card` is `summary_large_image`, or when it
names no summary card and its `og:image` is at least 400 pixels wide and wider than it is
tall. `video` is an MP4 or WebM file named by `og:video`, never an embedded player.

Links to X posts (`x.com`, `twitter.com` and common mirrors such as `fxtwitter.com`) are
read from the public FxTwitter API at `api.fxtwitter.com`, which sends each such link to
that third party. These previews have `kind` `post`. `post` holds `url, authorName,
authorHandle, authorAvatar, text, publishedAt, replies, reposts, likes`, up to four
`media` items (`type` `image`, `video` or `gif`, with `url, thumbnail, width, height`)
and `quote`, the quoted post with no further `quote`. The page fields are filled from
the post too, so clients that only draw page cards still show it. If the API has
nothing, the link is previewed as a page. `messaging.x_post_previews = false` sends X
links nowhere but X itself.

AFK is connection-scoped. While `afk` is true, both `muted` and `deafened` are
reported as true and the server closes and blocks producers and consumers for
that connection. Setting `afk` to false restores its self-mute and self-deafen
settings. Channel members include `afk` and `afkMessage` in snapshots and member
events. Messages are single lines of up to 120 characters and are shared while
AFK. An empty string clears the message.

Someone else can also set a connection AFK; only that connection can clear it,
with `presence.set` and `afk: false`. `moderation.afk` needs the same grants and
rank as `moderation.mute`. The server also marks a connection in a voice channel
AFK after `afkTimeoutMinutes` (default 15, 0 to turn it off, at most 1440) in
which it has not spoken or sent `presence.set`, `channel.join`, `channel.leave`,
`channel.view`, `chat.typing`, `message.send`, `message.edit`, `message.delete`,
`message.react`, `message.pin`, `message.search`, `direct.send`, `direct.edit`,
`direct.delete` or `direct.poke`. Both clear the AFK message. Changing the
timeout restarts it for every connection.

Typing indicators are ephemeral and never stored. Servers that support them
advertise `typingIndicators` in server info. Clients send `chat.typing` at most
once every 3 seconds while drafting a new message. They treat an indicator as
ended 6 seconds after the last ping or when that account's message arrives.
Channel pings require chat access to the channel and reach its chat readers,
except the sender's own connections. Direct pings require `sendDirectMessages`
and reach the recipient's online devices; they succeed without effect when the
recipient is offline. Pings share a per-account limit of 40 per minute.

## Talk power

Servers that support talk power advertise `talkPower` in server info. Every channel has a
`neededTalkPower` (0–1000, default 0) and every role a `talkPower` (0–1000). New servers
start built-in roles at Guest 0, Member 0, Moderator 50, Administrator 75 and Owner 100.
An account's talk power is the highest among its roles. Speaking, sharing a screen, using a
camera and whispering into a channel need `speak` there and talk power at least the channel's
`neededTalkPower`. The Owner always passes. Changing a channel's `neededTalkPower` needs the
usual `editChannels` grant. A connection that falls below the bar stops sending at once.

Members carry `canTalk`, which reports the talk power check alone (mutes are separate),
`talkGranted` (`{expiresAt}` or null) and `talkRequest` (`{message, requestedAt}` or null).
A member who may `speak` but lacks talk power can send `talk.request`, which replaces any
earlier request and is limited to 6 a minute. `talk.cancelRequest` withdraws it.

`talk.grant`, `talk.revoke` and `talk.dismissRequest` need `grantTalkPower` in the target's
current channel, and the target must rank below the caller, as with `moderation.mute`. The
permission is channel-scoped and by default held by Moderator and above. A grant lets the
connection talk in that one channel and clears its request. It ends when the connection
leaves the channel, when it is revoked, or `expiresInSeconds` after it was made; without
that field it lasts until the connection leaves. Grants are per connection and are not
stored, so a reconnect or restart ends them. Grants, revokes and dismissals are audited as
`talk.granted`, `talk.revoked` and `talk.request_dismissed`.

## Encrypted direct messages

Snapshots advertise `directMessages: {maxBytes, persistent, offlineDelivery, canSend}`.
Both accounts live on the same server. Clients keep a connection to each saved server,
so a direct message reaches the recipient on that server regardless of which server
they are viewing. Sending requires server-level `sendDirectMessages` permission and a
recipient with an enrolled identity. The server derives the sender from the
authenticated socket and delivers `direct.created` to both accounts’ active
devices. Packets include `id, senderId, recipientId, createdAt, nonce, ciphertext,
signature`. The server supplies `createdAt` and uses it for retention and history order.

Senders edit and delete their own packets. `direct.edit` replaces the ciphertext,
nonce and signature for an existing ID without changing `createdAt`, sets `editedAt`
and broadcasts `direct.edited`. Recipients verify the new signature before applying
the edit. `direct.delete` removes the packet from history and broadcasts
`direct.deleted`. With persistence disabled, edits and deletes can still update the
offline queue. For delivered packets, the server keeps ownership records for the
most recent 10,000 in memory for up to one hour. Changing one of these packets
requires a connected recipient and a matching ownership record. Otherwise the
server returns `NOT_FOUND`.

The recipient can be offline when the server accepts a packet. `direct.send` returns
`{messageId, queued}`, where `queued` is true when no recipient device was connected.
The server holds a queued packet until a recipient device fetches it with
`direct.pending`, which returns up to 100 of the oldest undelivered packets addressed
to the caller, oldest first, each with the sender's current `senderName`. The response
may contain fewer packets to fit the WebSocket frame budget. The client then sends `direct.ack` with
`{ids}` (1 to 100 packet IDs). Repeat until `direct.pending` returns an empty list.
Clients call `direct.pending` after each successful `connection.authenticate`.
Acknowledging an unknown or already delivered ID has no effect. A recipient holds at
most `messaging.offline_delivery_queue` undelivered packets, of which one sender may
hold at most `messaging.offline_delivery_per_sender`. Further offline sends return `LIMIT`. The sender can retry an identical packet using the same ID.

With `persistent` enabled, delivered packets stay in history until the
`messaging.retention_hours` cutoff, and undelivered packets follow the same cutoff.
History returns up to 10 packets newest first, breaking ties by ID. Pass the
returned `next` as `before` to load another page. With persistence disabled, inbox
and history are empty. The server deletes each queued packet when a recipient device
acknowledges it, or after `messaging.offline_delivery_hours`. A packet delivered to a
connected device is not stored.
The encrypted requests are separate from channel chat. The server rejects legacy
plaintext direct-message sends.

Snapshots advertise poke support through `pokeMaxLength`. A poke requires
`sendDirectMessages` permission and an active recipient on the same server.
The server delivers `direct.poked` to the recipient's active devices immediately.
The optional single-line note travels as text over the WebSocket and is not stored
in direct message history. Pokes have a separate rate limit of six per minute per account.

Servers that support DM blocks include the signed-in account’s `blockedAccounts`
in `snapshot.directMessages`. `direct.block` adds or removes an account from that
list and invalidates the blocker’s active snapshots. While a block is in place, the
server rejects new DMs, attachment uploads, edits, and pokes between the accounts
and suppresses direct typing indicators. Adding a block removes incoming packets
still in the offline queue, including their attachments. Delivered history remains
available under the usual retention rules.

Clients check that `ownPublicKey` matches their enrolled identity and verify the
conversation safety code out of band before sending or decrypting. Compute the code
as the first 16 bytes of SHA-256, rendered as hex, over the UTF-8 compact JSON array
`["korero-direct-safety-code-v1", serverId, participants]`. Each participant is
`[accountId, publicKey]` and the two entries sort by account ID. Pin the verified
code locally and refuse a changed value.

Convert the local Ed25519 seed and the peer’s validated Ed25519 public key to
X25519 with a standard implementation. Reject small-order and non-prime-order peer
points and an all-zero shared secret. Generate a random UUIDv4 `id` and a random
12-byte nonce for each message. Derive a 32-byte AES key from the shared secret
using HKDF-SHA-256 with a 32-byte zero salt and the UTF-8 compact JSON array
`["korero-direct-message-v1", serverId, senderId, recipientId, id]` as the
information parameter. Use the same array as AES-256-GCM associated data. Encrypt
1 to `maxBytes` of UTF-8 text and append the 16-byte authentication tag.
Encode the nonce and tagged ciphertext as unpadded base64url. Extend the associated-data
array with the two encoded strings in that order, sign its UTF-8 compact JSON
with Ed25519 and encode that signature as unpadded base64url. Clients verify the
signature against the pinned sender identity and authenticate the ciphertext
before displaying text.

### Cross-server contact proofs

Servers advertise `directMessages.contactProof: true` in the snapshot. The requesting
client generates a random 32-byte nonce encoded as unpadded base64url and keeps it
pending for at most 25 seconds. The server relays `direct.contactProof` with the
requester's account ID and nonce to the target account's active devices. It accepts
responses for up to 30 seconds from that account and forwards them to the requesting
socket, with the target's account ID as `accountId`.

The target signs the UTF-8 compact JSON array
`["korero-direct-contact-proof-v1", origin, serverId, requesterId, holderId, publicKey, nonce]`
with Ed25519. The target uses its connected origin, server ID, account ID, and key.
The signature uses unpadded base64url. The requester verifies the signature using the
expected public key and the exact pending context, consumes the first valid response,
and discards pending requests when the connection changes. Each server route needs its
own proof. The proof links a key holder to a server account for contact grouping.
The DM safety-code checks and server-local encryption context apply to each route.

### Direct message content

The encrypted text may be a rich envelope: the line `\0korero-rich-message-v1`, a newline,
and compact JSON `{text, html, stickerId?}`. `html` follows the channel markup rules, so it
can carry custom emoji spans, and `stickerId` sends a sticker with empty `text`. Clients load
these images from GET `/api/v1/emojis/:id`, so the server can tell which custom emojis
and stickers a client displays, even though it can't read the message.

## Custom emojis and stickers

A server keeps one catalog of custom emojis and stickers. Any signed-in account can read
the catalog and its images. Only roles with `manageEmojis` can upload, rename or delete
entries. Each entry has `id, kind, name, mime, size, width, height, animated, createdBy,
createdAt`. Names match `^[a-z0-9_]{2,32}$` and are unique within a kind. Images must be PNG,
GIF or WebP, and may be animated. The server works out `mime` from the bytes. Emojis are at most
`customEmojiLimits.emojiBytes` and 128 pixels per side. Stickers are at most `stickerBytes` and
320 pixels per side. Uploads that break these rules fail with `INVALID_REQUEST`. A duplicate
name fails with `CONFLICT`. When the catalog's total size or item count would go over its
budget, the upload fails with `LIMIT`. An ID always refers to the same image bytes, so
clients may cache images by ID indefinitely. Uploads, renames and deletes are audit-logged
as `emoji.created`, `emoji.renamed` and `emoji.deleted`.

## WebRTC negotiation

Use the object field names and types from the [mediasoup v3 RTP reference](https://mediasoup.org/documentation/v3/mediasoup/rtp-parameters-and-capabilities/)
and [transport API](https://mediasoup.org/documentation/v3/mediasoup/api/).
A client must join first, load the router RTP capabilities, then negotiate
its send and receive transports separately. Media operations use membership and
ownership scope. Client-supplied account IDs never establish media ownership.

| Type | Payload fields | Success payload |
| --- | --- | --- |
| `media.capabilities` | `kind?: "video"` | Router RTP capabilities, plus `iceServers` for video |
| `media.transport.create` | `direction` (`send` or `receive`), `forceTcp?`, `kind?: "video"`, `videoSource?: "camera"`, `whisperChannelId?`, `whisperPassword?` | `{id, iceCandidates, iceParameters, dtlsParameters}` |
| `media.transport.connect` | `transportId, dtlsParameters` | `{}` |
| `media.transport.close` | `transportId` | `{}` |
| `media.transport.stats` | `transportId` | mediasoup WebRTC transport stats array |
| `media.ice.restart` | `transportId` | New ICE parameters |
| `media.producers` | — | Array of accessible `producerId, connectionId, paused, speaking` |
| `media.producer.create` | `transportId, kind, rtpParameters` with kind `audio` or `video` | `{id}` |
| `media.producer.pause`, `resume`, `close` | `producerId` | `{}` |
| `media.consumer.create` | `transportId, producerId, rtpCapabilities` | `{id, producerId, accountId, kind, rtpParameters, producerPaused}` |
| `media.consumer.pause`, `resume`, `close` | `consumerId` | `{}` |
| `media.key` | `keys`, an array of `{connectionId, generation, ciphertext, signature}` for recipients in the same encrypted channel | `{}` |

On the sending side, route the WebRTC transport's DTLS connect and produce
callbacks through their respective requests. On the receiving side, create the
consumer on the server, add the matching WebRTC consumer locally, then send
`media.consumer.resume`. For late joins, query `media.producers` before consuming.
A receiving connection can have one consumer per producer. Close the existing
consumer before creating another for the same producer on a different transport.
For ICE restart, apply the returned ICE parameters through the client transport.
If the worker resets or the client changes rooms, discard stale media IDs and transports.

Voice uses Opus at 48 kHz. SDP advertises Opus with two-channel capability
as required for interop. Clients default to mono capture and can negotiate stereo,
DTX, FEC and a target 20 ms packetization interval where supported. The advertised
target bitrate defaults to 64 kbit/s. A channel's `audioBitrate` can override
the server default with a value from 32000 to 128000 bits per second. Setting it
requires `manageSettings` and the applicable channel editing permissions. Use
`null` to inherit the server default. Use the effective bitrate in the sender's
Opus codec options. The worker applies a separate ingress ceiling for microphone
and whisper RTP and an aggregate egress ceiling for outgoing RTP.

Servers advertising `screenSharing` support a separate screen transport in each
direction. Publishing requires `speak` and `shareScreen` in the joined channel,
reflected by the snapshot's `canShareScreen` field. Screen sharing uses VP8 or H.264 (constrained baseline,
`profile-level-id` `42e01f`) and can include one Opus source-audio track. VP8 is listed first, so a client that
does not choose a codec sends VP8. Clients should prefer H.264 when they can send it, because browsers can encode
it in hardware. A viewer whose `rtpCapabilities` cannot decode the sender's codec gets `CODEC_UNSUPPORTED` from
`media.consumer.create`.
Publish optional source audio before publishing video. Discover both IDs in the
snapshot's `screens` array or through `media.screenAvailable`. A repeat event for
the same video producer updates its audio ID. Screen shares include a
`viewerCount`, updated by `media.screenViewersChanged`. The count includes
distinct accounts with an active screen-video consumer. Only the publishing connection receives the
`viewerAccountIds` list. Consuming screen media requires a screen receive
transport. `media.producers` lists microphone audio.

A microphone send transport can set `whisperChannelId` to route only to a
different occupied channel. The sender stays joined to their source channel.
Close the normal microphone send transport before requesting a whisper transport.
The sender needs `speak` and `whisper` in both channels and `join` in the
destination. Supply `whisperPassword` when the destination has a password. The
destination password and both channels' permissions are rechecked during the
route lifetime. The destination receives the usual microphone producer events
with `whisperFrom` on `media.producerAvailable`. Its snapshot lists the current
whispers as `{producerId, from}`. Read-only views of other rooms omit that list.
The transport closes when the sender leaves or is muted, deafened or AFK, or when
the destination empties or becomes inaccessible. `media.whisperEnded` reports
the source `channelId` and closed `transportId` to the sender.
Encrypted channels refuse incoming whispers. A whisper to an ordinary channel
uses that channel's hop-by-hop media transport.

An array in the snapshot's `cameras` field indicates webcam support. For camera
send and receive transports use `kind: "video"` with `videoSource: "camera"`.
Camera transports carry VP8 or H.264 video at up to 6 Mbit/s. They are separate from
screen transports, which continue to use the default video source. A camera
produces one video track and requires `speak` and `useCamera` in the joined channel,
reflected by the snapshot's `canUseCamera` field. Self-mute
affects microphone voice while camera video stays on. Discover camera producers
in `cameras` or through `media.cameraAvailable`.

### End-to-end encrypted media

In channels with `e2ee: true`, attach encoded-frame transforms to each sender
before negotiation and to each receiver before resuming its consumer. Encrypt
Opus audio and VP8 video for microphone, screen share and camera streams. On
receipt, select the sender's key by its producer connection ID and frame
generation. Drop frames whose keys are unavailable or whose authentication fails.
The SDK provides the frame format, key wrapping and key lifecycle. [Voice encryption design](superpowers/specs/2026-12-21-voice-e2ee-design.md)

`media.key` relays 1–`limits.users_per_channel` wrapped keys, subject to 120
requests per minute per connection. `generation` is a uint32. `ciphertext` is
59 unpadded base64url characters and `signature` is 86. The server checks all
recipients before sending anything. Each recipient receives its own packet with
the sender's `connectionId` and `accountId`. Senders and recipients must be
different connections in the same encrypted channel.

## Events

| Event | Payload |
| --- | --- |
| `presence.changed` | `accountId, displayName, avatarId, roles, badge, connections` |
| `presence.offline` | `accountId` |
| `channel.userJoined`, `channel.userChanged` | `channelId` and Member fields |
| `channel.userLeft` | `channelId, connectionId, accountId` |
| `channel.changed` | `channelId` or null for a move or removal by the server |
| `channel.viewEnded` | `channelId` when the server ends a chat subscription |
| `state.invalidated` | `{}`, re-fetch snapshot |
| `server.changed` | `name, registration` |
| `emoji.updated` | Custom emoji, after an upload or rename |
| `emoji.deleted` | `id` |
| `message.created` | Message |
| `message.edited` | `messageId, text, html?, editedAt, channelId?, mentions?` (channel ID for stored messages) |
| `message.deleted` | `messageId, channelId?` (channel ID for stored channel messages) |
| `messages.purged` | `accountId`. Sent to every connection after a kick, a ban or an account deletion removed everything the account sent; drop its channel and direct messages |
| `message.pinChanged` | `channelId, messageId, pinnedAt` (`pinnedAt` is null after unpinning) |
| `message.reactionsChanged` | `channelId, messageId, emoji, count, accountId, reacted` |
| `message.mentioned` | `channelId, messageId, senderId, senderName, text` (up to 120 characters) |
| `direct.created` | Encrypted direct message packet |
| `direct.edited` | Encrypted direct message packet with `editedAt` |
| `direct.deleted` | `id, senderId, recipientId` |
| `direct.poked` | `id, senderId, senderName, recipientId, message?` |
| `direct.contactProof` | `accountId, nonce, signature?` (the sender's account, with a signature only in a response) |
| `chat.typing` | `channelId?, accountId, displayName` (no `channelId` for direct messages) |
| `media.key` | `connectionId, accountId, generation, ciphertext, signature` (`connectionId` and `accountId` identify the sender) |
| `media.producerAvailable` | `channelId, producerId, connectionId` |
| `media.producerClosed` | `channelId, producerId` |
| `media.producerState` | `producerId, paused` |
| `media.screenAvailable` | `channelId, producerId, connectionId, audioProducerId?, screenNumber?, viewerCount, viewerAccountIds?` |
| `media.screenClosed` | `channelId, producerId` |
| `media.screenViewersChanged` | `channelId, producerId, viewerCount, viewerAccountIds?` |
| `media.screenTransportFailed` | `channelId, transportId, reason` |
| `media.cameraAvailable` | `channelId, producerId, connectionId` |
| `media.cameraClosed` | `channelId, producerId` |
| `media.cameraTransportFailed` | `channelId, transportId, reason` |
| `media.consumerClosed` | `consumerId, producerId` |
| `media.speaking` | `producerId, speaking` |
| `media.transportState` | `transportId, state` |
| `media.transportFailed` | `transportId, reason` |
| `media.reset` | `channelId, reason` |

Events can arrive before the response to the operation that triggered them.
Speaking is sampled from SFU audio-level observations, so it may not represent
every transition or identify silent clients.

## Error codes

| Code | HTTP status | Meaning |
| --- | --- | --- |
| `INVALID_REQUEST` | 400 | Invalid envelope, fields or operation input |
| `VERSION_UNSUPPORTED` | 400 | Server and client could not agree on a version |
| `AUTH_FAILED` | 401 | Missing, invalid, expired or revoked credentials |
| `FORBIDDEN` | 403 | Authorization or origin check failed |
| `NOT_FOUND` | 404 | Resource unavailable in the caller's scope |
| `CONFLICT` | 409 | Request conflicts with current state |
| `CODEC_UNSUPPORTED` | 415 | The viewer's RTP capabilities cannot decode the producer's codec |
| `E2EE_UNSUPPORTED` | 415 | A connection needs end-to-end encrypted media support to enter the channel |
| `REFRESH_RETRY` | 409 | A newer refresh generation already exists |
| `LIMIT` | 429 | Resource limit |
| `RATE_LIMITED` | 429 | Request rate exceeded |
| `UNAVAILABLE` | 503 | Media worker or service unavailable |
| `INTERNAL` | 500 | Unexpected server failure |

## Voice channel activities

The activity allowlist includes `watch-party` (Social) and `whiteboard`
(Creative). Both start when created, accept late joins and use the same
channel permissions and reconnect grace periods as games. The catalogue
describes lobby, readiness, results, rematches, audio and concurrency
capabilities. Accounts can watch with spectator permission. Spectators
cannot submit playback or board actions.

`activity.action` still takes an `actionId` and a state revision. Games
require an exact state revision. Watch Party orders accepted commands on
the server and validates playback generations and queue revisions for
source- or order-dependent commands. Whiteboard merges operations on
independent objects. Object edits, including text edits, require the
object revision. Request IDs are deduplicated per participant within a
bounded retry window.

Watch Party state includes a playback position anchored to a server
timestamp, a controller, playback generation and queue revision.
Opening Watch Party loads the current video directly from its provider
on that device. YouTube URLs resolve to a single video ID. Direct HTTPS URLs
must be public and query-free. Repeated videos have separate queue entry
IDs. The controller reports playback completion to advance the queue.
Local volume, mute and player controls have no effect on the call.

Whiteboard's activity view contains settings and the document revision.
`drawing.delta` events carry `from` and `to` revisions and a single
object change, point append or clear. Apply consecutive deltas and
recover from a gap with `activity.data.get`. Start with `{activityId,
offset: 0}` and reuse the returned `revision` and `next` offset for
each subsequent page. A page can conflict if its cached snapshot has
been evicted. Restart from offset zero in that case. `activity.signal`
sends transient cursor and preview data with server-assigned authorship.
Signals have their own rate limit and do not change document revisions.

Undo and redo are scoped to the participant who made the edit. If the
target has since changed, the edit conflicts. Clear requires the current
document revision, discards the undo history and is restricted to the
organiser. Board and queue state live in memory for the session.
