# End-to-End Encrypted Voice Channels — Design

## Goal

A voice channel can be created with end-to-end encrypted (E2EE) media. In an E2EE channel, every
voice, screen-share and camera frame is encrypted by the sending client and decrypted by the
receiving clients. The SFU only forwards ciphertext.

## Scope

- In scope: a channel's voice, screen share (with its audio) and camera media.
- Out of scope: the channel's text chat, which stays server-readable as it is today. Activities,
  speaking indicators, presence and all other signalling are also out of scope.
- Existing channels, including Lobby, stay unencrypted. No migration turns E2EE on.

## Decisions

1. **Set at creation, then fixed.** `channel.create` takes `e2ee: boolean`, and `channel.edit`
   cannot change it. Changing it mid-call would need a live transition, so there isn't one: to
   change it, delete the channel and make a new one.
2. **Default.** The create-channel form shows the toggle **on**. On the protocol,
   `channel.create` without `e2ee` creates an unencrypted channel, so existing SDK users and bots
   that create channels keep working.
3. **Both sides advertise support.** A client offers `features: ["voiceE2ee"]` in
   `connection.authenticate` when it can attach encoded-frame transforms and server info
   advertises `voiceE2ee: true`. The server
   refuses a join, move or temporary-channel auto-join into an E2EE channel from a connection
   without the feature, using the new error `E2EE_UNSUPPORTED`. That covers the music bot
   (`@roamhq/wrtc`), older app versions and browsers without transforms.
4. **No whispers into E2EE channels.** `canWhisper` is false when the target channel is E2EE. A
   whisper from an E2EE channel into a plain channel is unencrypted, like any plain-channel audio.
5. **VP8 for video.** Screen and camera producers in E2EE channels use VP8 whatever the
   screen-share codec setting says. H.264's packetizer parses NAL units, so it breaks on
   encrypted payloads. The cost is no hardware H.264 encoding in E2EE channels.
6. **Speaking indicators still come from the SFU.** They read the RFC 6464 audio-level RTP header
   extension, which stays in the clear. The server can therefore see who is talking and how
   loudly, but not what they say. This is documented and not hidden.
7. **Trust.** Each voice member's identity public key comes from the server in the member
   payload, the same trust the server already has for `direct.peer`. A member shows as
   **Verified** when that key matches a DM safety code pinned on this device. Otherwise they show
   as **Unverified**. Unverified members still get keys: the indicator is advice and doesn't block
   anyone, which matches how the product treats trust outside DMs.
8. **Key pinning (trust on first use).** The first time this device sees an account's identity
   key in an E2EE channel, it stores the key for that server and the signed-in identity. Later:
   - **Changed key:** the stored key differs from the one the server now sends. The app neither
     sends keys to that account's connections nor accepts keys from them. The call view shows a
     warning until someone in the call picks "Trust new key", which replaces the stored key. An
     account's identity key doesn't normally change, so a change suggests the server may be
     intercepting the call.
   - **Conflicting keys:** connections of one account in the same channel carry different keys.
     All of that account's connections are blocked, with a warning and no option to trust. This
     is never legitimate, because an account has exactly one identity key.
   - A server can still swap a key the first time an account is seen. Pinning stops it from
     doing so silently afterwards.
9. **Verifying members uses the DM safety code.** A voice member is verified with exactly the
   same safety code as a DM with them (`directConversation(...).safetyCode`), compared in person
   or over a trusted channel, and stored under the same pin key
   (`direct-safety-code:[serverId, ownPublicKey, ownId, peerId]`). Verifying in either place
   counts in both. A DM pin outranks the first-use pin:
   - If a DM pin exists and doesn't match the member's current key, the member is "changed",
     even if the first-use pin matches.
   - "Trust new key" stores the new first-use pin and deletes the stale DM pin, so the member
     shows as Unverified, not Verified, until the codes are compared again.
   - Verifying needs no DM conversation with the member and doesn't create a contact.

## Key scheme

- **Participant:** one voice connection (`connectionId`), so the same account on two devices
  counts as two participants. The identity key is the account's Ed25519 key, which is shared
  across its devices.
- **Sender key:** 16 random bytes per participant, with a `generation` (a uint32 that starts at
  0). Each sender encrypts only with its own current sender key.
- **Frame key:** HKDF-SHA-256 of the sender key, with info
  `["korero-voice-frame-v1", channelId, senderConnectionId, generation]`. It gives an AES-GCM-128
  key and a 12-byte salt.
- **Frame format:** `clearHeader || AES-GCM(ciphertext+16-byte tag) || counter(8, BE) ||
  generation(4, BE) || version(1)=0x01`.
  - IV = `salt XOR (0x00000000 || counter)`. One sending cipher is shared across tracks.
    Its counter starts at a random value below 2^63 and goes up by one for every frame
    the sender encrypts under that generation.
  - AAD = `clearHeader || counter || generation || version`.
  - `clearHeader` is 1 byte for Opus, 10 bytes for a VP8 key frame and 3 bytes for a VP8 delta
    frame.
- **Ratchet on join:** each existing sender moves to
  `next = HKDF(senderKey, info ["korero-voice-ratchet-v1"])` with `generation + 1`, sends `next`
  to the joiner only, and switches straight away. Other receivers derive `next` themselves when
  they see `generation + 1`, up to 8 steps ahead. The joiner never gets an earlier key.
- **Rotation on leave:** each remaining sender generates a new random key with `generation + 1`,
  sends it to every remaining participant, and switches to it **1000 ms** later. Receivers keep
  the previous generation for **10 s**.
- **Key wrap (sender to recipient):** X25519 of the account keys (Ed25519 converted to
  Montgomery, as in `directConversation`), then HKDF with info
  `["korero-voice-key-v1", serverId, channelId, senderConnectionId, recipientConnectionId, generation]`
  to an AES-GCM-256 key. The message is a random 12-byte IV followed by
  `AES-GCM(senderKey, aad=info)`. An Ed25519 signature covers `transcript([...info, ciphertext])`.
- **Relay:** request `media.key { keys: [{ connectionId, generation, ciphertext, signature }] }`
  (1 to `users_per_channel` entries). The server checks that the sender and each target are
  members of the same E2EE channel, then sends each target the event
  `media.key { connectionId, accountId, generation, ciphertext, signature }`. Rate limit: 120
  requests a minute per connection.

## UI

- Create channel: a control labelled "End-to-end encrypted voice", on by default where the
  server supports it. The hint explains that it covers voice, screen shares and cameras and
  that channel chat is server-readable. The edit form shows the state read-only.
- Encrypted channels show a shield at the right edge of the channel row and mobile channel header. The tooltip reads "End-to-end encrypted voice".
- The call view shows a shield with the "Encrypted" status. Each member shows Verified or Unverified. A member whose
  key hasn't arrived for 5 s shows "Waiting for keys".
- Each Unverified member has a "Verify" action. It opens the same safety-code dialog as DMs
  (the code in groups of four and a field to type the other person's code), and on a match the
  member becomes Verified. Verified members can open the dialog to view their code.
- Changed key: the member shows "Key changed", and the call view shows the banner
  "{name}'s security key changed. The server may be listening in. Trust the new key only if
  {name} confirms they changed it." with a "Trust new key" button.
- Conflicting keys: the member shows "Key conflict", and the call view shows the banner
  "{name} is using two different security keys in this call. The server may be listening in.
  Their audio is blocked."
- A join refused with `E2EE_UNSUPPORTED` shows "This channel uses end-to-end encrypted voice,
  which this app can't do. Update Korero or use the desktop app."
