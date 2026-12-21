import { getSchemaValidator, t } from "elysia";
import { invisibleNameCharacters } from "../../../sdk/src/names";
import { channelPermissions, MAX_TALK_POWER, permissions } from "../database";
import { fail } from "../security/errors";

const object = <P extends Parameters<typeof t.Object>[0]>(properties: P) =>
  t.Object(properties, { additionalProperties: false });
const text = (maximum: number, minimum = 1) =>
  t.String({ minLength: minimum, maxLength: maximum });
const int = (minimum: number, maximum: number) =>
  t.Integer({ minimum, maximum });
const list = <S extends Parameters<typeof t.Array>[0]>(
  items: S,
  maxItems: number,
  minItems = 0,
) => t.Array(items, { minItems, maxItems });
const optional = t.Optional;
const nullable = <S extends Parameters<typeof t.Optional>[0]>(schema: S) =>
  t.Union([schema, t.Null()]);
const empty = object({});
export const uuidBody =
  "[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}";
export const uuid = new RegExp(`^${uuidBody}$`);
export const id = t.String({ pattern: uuid.source });
export const token = t.String({ pattern: "^[A-Za-z0-9_-]{43}$" });
const displayName = t.String({
  minLength: 1,
  maxLength: 80,
  pattern: `^(?=.*\\S)[^\\u0000-\\u001f\\u007f${invisibleNameCharacters}]+$`,
});
const deviceName = displayName;
const roleName = t.String({
  minLength: 1,
  maxLength: 80,
  pattern: `^(?=.*\\S)[^/\\u0000-\\u001f\\u007f${invisibleNameCharacters}]+$`,
});
const talkPower = int(0, MAX_TALK_POWER);
/** Roles are referenced by ID; names are editable labels. */
const roleId = id;
const requestId = int(1, Number.MAX_SAFE_INTEGER);
const identityProof = {
  id: token,
  signature: t.String({ pattern: "^[A-Za-z0-9_-]{86}$" }),
};
const enrollmentProof = object(identityProof);
const password = text(128);
const workValue = t.Union([
  t.String({ maxLength: 256 }),
  t.Number(),
  t.Boolean(),
  t.Null(),
]);
const workProof = object({
  challenge: object({
    parameters: object({
      algorithm: text(32),
      nonce: text(256),
      salt: text(256),
      cost: int(1, 10_000_000),
      keyLength: int(1, 64),
      keyPrefix: text(128),
      keySignature: optional(text(256)),
      memoryCost: optional(int(1, 10_000_000)),
      parallelism: optional(int(1, 64)),
      expiresAt: optional(int(0, Number.MAX_SAFE_INTEGER)),
      data: optional(
        t.Record(t.String({ maxLength: 64 }), workValue, { maxProperties: 16 }),
      ),
    }),
    signature: text(256),
  }),
  solution: object({
    counter: int(0, 4294967295),
    derivedKey: text(256),
    time: optional(t.Number({ minimum: 0 })),
  }),
});
const invitationExpiry = int(1, 8640000000000000);
export const bytesPerMiB = 1024 * 1024;
export const defaultAttachmentMiB = 4;
/** The largest file limit administrators may choose: the server's persistent attachment storage, in whole MiB. */
export const maxSupportedAttachmentMiB = (storedAttachmentBytes: number) =>
  Math.floor(storedAttachmentBytes / bytesPerMiB);
/** Minutes without activity before the server marks a voice connection AFK. Zero turns the timer off. */
export const defaultAfkTimeoutMinutes = 15;
export const maxAfkTimeoutMinutes = 1440;
export const attachmentDataLength = (bytes: number) => Math.ceil(bytes / 3) * 4;
/** Files one channel or direct message can carry. */
export const maxAttachmentsPerMessage = 10;
/** Bytes an encrypted direct message file adds to the plaintext: the AES-GCM nonce and tag. */
export const directAttachmentOverhead = 28;
/** Room for the JSON envelope, caption, formatting and escaped file names. */
const attachmentEnvelopeBytes = 256 * 1024;
export const attachmentBodyLimit = (fileBytes: number) => attachmentDataLength(fileBytes) * maxAttachmentsPerMessage + attachmentEnvelopeBytes;

/** Longest side, in pixels, of an uploaded custom emoji and custom sticker. */
export const customEmojiMaxSide = 128;
export const customStickerMaxSide = 320;
export const customEmojiName = /^[a-z0-9_]{2,32}$/;
/** A reaction that names a custom emoji by its ID. */
export const customReaction = new RegExp(`^custom:${uuidBody}$`);
export const maxProfilePictureBytes = 192 * 1024;
export const maxScreenVideoBitrate = 12000000;
const richMessageHtml = optional(text(32768));
const messageMentions = optional(
  object({
    accounts: optional(list(id, 20)),
    roles: optional(list(roleId, 5)),
  }),
);
export const httpBodies = {
  identityChallenge: object({
    operation: t.UnionEnum(["login", "register", "bootstrap", "delete"]),
    publicKey: t.String({ pattern: "^[A-Za-z0-9_-]{43}$" }),
    deviceName,
    origin: text(512),
  }),
  identityProof: object({ ...identityProof, password: optional(password) }),
  identityDeletion: object(identityProof),
  register: object({
    displayName,
    deviceName,
    invitation: optional(token),
    password: optional(password),
    identity: enrollmentProof,
    /** A solved ALTCHA challenge from `POST /api/v1/auth/work`, required unless the server turned the requirement off. */
    work: optional(workProof),
  }),
  refresh: object({ refreshToken: token }),
  bootstrap: object({
    token,
    displayName,
    deviceName,
    password: optional(password),
    identity: enrollmentProof,
  }),
  account: object({ displayName }),
  profilePicture: object({
    data: nullable(
      t.String({
        minLength: 4,
        maxLength: attachmentDataLength(maxProfilePictureBytes),
        pattern: "^[A-Za-z0-9+/]+={0,2}$",
      }),
    ),
  }),
  serverPassword: object({ password: nullable(password) }),
  invitationUpdate: object({
    expiresAt: optional(nullable(invitationExpiry)),
    usesLeft: optional(nullable(int(0, 10000))),
  }),
  roleCreate: object({
    name: roleName,
    permissions: list(t.UnionEnum([...permissions]), permissions.length),
    mentionable: optional(t.Boolean()),
    badgeHidden: optional(t.Boolean()),
    talkPower: optional(talkPower),
  }),
  /** Omitted fields keep their current value. */
  roleEdit: object({
    id: roleId,
    name: optional(roleName),
    permissions: optional(
      list(t.UnionEnum([...permissions]), permissions.length),
    ),
    mentionable: optional(t.Boolean()),
    /** Hidden roles are left out of member badges; clients show the next held role instead. */
    badgeHidden: optional(t.Boolean()),
    /** Members may speak where a channel's needed talk power is at most their highest role's. */
    talkPower: optional(talkPower),
  }),
  accountBadge: object({
    accountId: id,
    badge: nullable(
      t.String({
        minLength: 1,
        maxLength: 32,
        pattern: "^(?=.*\\S)[^\\u0000-\\u001f\\u007f]+$",
      }),
    ),
  }),
  deleteRole: object({ id: roleId }),
  serverPreferences: object({
    motd: optional(
      t.String({
        maxLength: 1000,
        pattern: "^[^\\u0000-\\u0008\\u000b\\u000c\\u000e-\\u001f\\u007f]*$",
      }),
    ),
    /** Formatted MOTD in the chat markup allowlist; an empty string clears it. Omitted alongside a new `motd` clears it too. */
    motdHtml: optional(t.String({ maxLength: 32768 })),
    defaultRole: optional(roleId),
    defaultAudioBitrate: optional(nullable(int(32000, 128000))),
    /** Checked against `limits.stored_attachment_bytes` when saved. */
    maxAttachmentMiB: optional(int(1, Number.MAX_SAFE_INTEGER)),
    afkTimeoutMinutes: optional(int(0, maxAfkTimeoutMinutes)),
  }),
  channelOrder: object({
    channelId: id,
    targetId: id,
    placement: t.UnionEnum(["before", "after", "inside"]),
    parentId: optional(nullable(id)),
  }),
  serverBanner: object({ bannerImageUrl: nullable(text(512)) }),
  channelPermissions: object({
    changes: list(
      object({
        role: roleId,
        permission: t.UnionEnum([...channelPermissions]),
        allow: nullable(t.Boolean()),
      }),
      512,
      1,
    ),
  }),
  customEmojiUpload: object({
    kind: t.UnionEnum(["emoji", "sticker"]),
    name: text(32),
    data: t.String({
      minLength: 4,
      maxLength: attachmentDataLength(4194304),
      pattern: "^[A-Za-z0-9+/]+={0,2}$",
    }),
  }),
  /** File sizes are checked against the administrator's current limit after the bounded body is read. */
  attachmentUpload: object({
    connectionId: id,
    channelId: id,
    text: text(8192, 0),
    html: richMessageHtml,
    replyTo: optional(id),
    mentions: messageMentions,
    files: list(
      object({
        name: t.String({
          minLength: 1,
          maxLength: 255,
          pattern: "^[^\\u0000-\\u001f\\u007f/:\\\\]+$",
        }),
        data: t.String({ minLength: 4, pattern: "^[A-Za-z0-9+/]+={0,2}$" }),
      }),
      maxAttachmentsPerMessage,
      1,
    ),
  }),
  /** A direct message packet with its files, each encrypted by the sender. The file names travel inside the ciphertext. */
  directAttachmentUpload: object({
    connectionId: id,
    accountId: id,
    id,
    nonce: t.String({
      minLength: 16,
      maxLength: 16,
      pattern: "^[A-Za-z0-9_-]+$",
    }),
    ciphertext: t.String({
      minLength: 23,
      maxLength: 10944,
      pattern: "^[A-Za-z0-9_-]+$",
    }),
    signature: t.String({
      minLength: 86,
      maxLength: 86,
      pattern: "^[A-Za-z0-9_-]+$",
    }),
    files: list(
      object({
        data: t.String({ minLength: 4, pattern: "^[A-Za-z0-9+/]+={0,2}$" }),
      }),
      maxAttachmentsPerMessage,
      1,
    ),
  }),
};
export const auditQuery = object({
  before: optional(
    t.Numeric({ minimum: 1, maximum: Number.MAX_SAFE_INTEGER, multipleOf: 1 }),
  ),
  actorId: optional(id),
  prefix: optional(t.String({ pattern: "^[a-z]{1,24}$" })),
});

const codecParameters = optional(
  t.Record(
    t.String({
      pattern: "^(?!constructor$|prototype$|__proto__$)[a-zA-Z0-9_-]{1,64}$",
    }),
    t.Union([text(256, 0), t.Number(), t.Boolean()]),
    { maxProperties: 48 },
  ),
);
const rtcpFeedback = optional(
  list(object({ type: text(64), parameter: optional(text(64, 0)) }), 16),
);
const headerUri = t.UnionEnum([
  "urn:ietf:params:rtp-hdrext:sdes:mid",
  "urn:ietf:params:rtp-hdrext:sdes:rtp-stream-id",
  "urn:ietf:params:rtp-hdrext:sdes:repaired-rtp-stream-id",
  "http://www.webrtc.org/experiments/rtp-hdrext/abs-send-time",
  "http://www.ietf.org/id/draft-holmer-rmcat-transport-wide-cc-extensions-01",
  "urn:ietf:params:rtp-hdrext:ssrc-audio-level",
  "https://aomediacodec.github.io/av1-rtp-spec/#dependency-descriptor-rtp-header-extension",
  "urn:3gpp:video-orientation",
  "http://www.webrtc.org/experiments/rtp-hdrext/abs-capture-time",
  "http://www.webrtc.org/experiments/rtp-hdrext/playout-delay",
  "urn:mediasoup:params:rtp-hdrext:packet-id",
]);
const payloadType = int(0, 127);
const ssrc = int(1, 4294967295);
const codec = {
  mimeType: t.String({
    pattern:
      "^([aA][uU][dD][iI][oO]/[oO][pP][uU][sS]|[vV][iI][dD][eE][oO]/([vV][pP]8|[hH]264|[rR][tT][xX]))$",
  }),
  clockRate: t.UnionEnum([48000, 90000]),
  channels: optional(int(1, 2)),
  parameters: codecParameters,
  rtcpFeedback,
};
const feedbackDirection = t.UnionEnum([
  "sendrecv",
  "sendonly",
  "recvonly",
  "inactive",
]);
const rtpCapabilities = object({
  codecs: list(
    object({
      kind: t.UnionEnum(["audio", "video"]),
      preferredPayloadType: payloadType,
      ...codec,
    }),
    // Opus, VP8, H.264 and an RTX entry for each video codec.
    6,
    1,
  ),
  headerExtensions: optional(
    list(
      object({
        kind: t.UnionEnum(["audio", "video"]),
        uri: headerUri,
        preferredId: int(1, 255),
        preferredEncrypt: optional(t.Boolean()),
        direction: optional(feedbackDirection),
      }),
      32,
    ),
  ),
});
const rtpParameters = object({
  mid: optional(text(32)),
  msid: optional(text(256)),
  codecs: list(object({ payloadType, ...codec }), 2, 1),
  headerExtensions: optional(
    list(
      object({
        uri: headerUri,
        id: int(1, 255),
        encrypt: optional(t.Boolean()),
        parameters: codecParameters,
      }),
      32,
    ),
  ),
  encodings: optional(
    list(
      object({
        ssrc: optional(ssrc),
        rid: optional(text(32)),
        codecPayloadType: optional(payloadType),
        rtx: optional(object({ ssrc })),
        active: optional(t.Boolean()),
        dtx: optional(t.Boolean()),
        scalabilityMode: optional(t.Literal("L1T1")),
        maxBitrate: optional(int(1, maxScreenVideoBitrate)),
      }),
      1,
      1,
    ),
  ),
  rtcp: optional(
    object({
      cname: optional(text(256)),
      reducedSize: optional(t.Boolean()),
      mux: optional(t.Boolean()),
    }),
  ),
});
const dtlsParameters = object({
  role: optional(t.UnionEnum(["auto", "client", "server"])),
  fingerprints: list(
    object({
      algorithm: t.UnionEnum([
        "sha-1",
        "sha-224",
        "sha-256",
        "sha-384",
        "sha-512",
      ]),
      value: t.String({
        minLength: 59,
        maxLength: 191,
        pattern: "^[A-Fa-f0-9]{2}(:[A-Fa-f0-9]{2})+$",
      }),
    }),
    8,
    1,
  ),
});
const transportId = object({ transportId: id });
const producerId = object({ producerId: id });
const consumerId = object({ consumerId: id });
const channelId = object({ channelId: id });
const channelIcon = t.String({
  minLength: 1,
  maxLength: 16,
  pattern: "^(?=.*\\S)[^\\u0000-\\u001f\\u007f]+$",
});
const channelName = t.String({
  minLength: 1,
  maxLength: 80,
  pattern: "^(?=.*\\S)[^\\u0000-\\u001f\\u007f]+$",
});
const channelDetails = {
  name: channelName,
  description: optional(text(1000, 0)),
  parentId: optional(nullable(id)),
  position: optional(int(0, 100000)),
  capacity: optional(nullable(int(1, 1024))),
  password: optional(nullable(text(128))),
  backgroundImageUrl: optional(nullable(text(512))),
  icon: optional(nullable(channelIcon)),
  audioBitrate: optional(nullable(int(32000, 128000))),
  neededTalkPower: optional(talkPower),
};
const directAccount = { accountId: id };
const directCursor = object({ id, createdAt: int(1, Number.MAX_SAFE_INTEGER) });
export const pokeMaxLength = 200;
export const talkRequestMaxLength = 100;
const activityId = object({ activityId: id });
const activityGameId = t.String({ pattern: "^[a-z0-9-]{1,32}$" });
const base64url = (minLength: number, maxLength = minLength) =>
  t.String({ minLength, maxLength, pattern: "^[A-Za-z0-9_-]+$" });
export const payloads = {
  "connection.authenticate": object({
    ticket: token,
    versions: list(int(1, 100000), 16, 1),
    features: optional(list(t.UnionEnum(["voiceE2ee"]), 8)),
  }),
  "connection.renew": object({ ticket: token }),
  heartbeat: empty,
  "state.get": empty,
  "channel.create": object({
    ...channelDetails,
    temporary: optional(t.Boolean()),
    e2ee: optional(t.Boolean()),
  }),
  "channel.edit": object({
    ...channelDetails,
    name: optional(channelName),
    channelId: id,
  }),
  "channel.delete": channelId,
  "channel.join": object({ channelId: id, password: optional(text(128)) }),
  "channel.leave": empty,
  "channel.view": object({ channelId: nullable(id) }),
  "channel.move": t.Union([
    object({ connectionId: id, channelId: id }),
    object({ connectionIds: list(id, 1024, 1), channelId: id }),
  ]),
  "presence.set": object({
    muted: optional(t.Boolean()),
    deafened: optional(t.Boolean()),
    afk: optional(t.Boolean()),
    afkMessage: optional(
      t.String({ maxLength: 120, pattern: "^[^\\u0000-\\u001f\\u007f]*$" }),
    ),
  }),
  "role.add": object({ accountId: id, role: roleId }),
  "role.remove": object({ accountId: id, role: roleId }),
  "channel.override": object({
    channelId: id,
    role: roleId,
    permission: t.UnionEnum([...channelPermissions]),
    allow: nullable(t.Boolean()),
  }),
  "moderation.mute": object({ connectionId: id, muted: t.Boolean() }),
  "talk.request": object({ message: optional(text(talkRequestMaxLength, 0)) }),
  "talk.cancelRequest": empty,
  /** Without `expiresInSeconds` the grant lasts until the member leaves the channel or it is revoked. */
  "talk.grant": object({
    connectionId: id,
    expiresInSeconds: optional(nullable(int(1, 86400))),
  }),
  "talk.revoke": object({ connectionId: id }),
  "talk.dismissRequest": object({ connectionId: id }),
  "moderation.deafen": object({ connectionId: id, deafened: t.Boolean() }),
  "moderation.afk": object({ connectionId: id }),
  "moderation.kick": object({ accountId: id }),
  "moderation.ban": object({
    accountId: id,
    expiresInSeconds: optional(int(1, 31536000)),
  }),
  "moderation.unban": object({ accountId: id }),
  "invitation.create": object({
    expiresInSeconds: optional(int(1, 31536000)),
    expiresAt: optional(invitationExpiry),
    uses: optional(int(1, 10000)),
  }),
  "invitation.list": empty,
  "invitation.analytics": empty,
  "invitation.update": object({
    invitationId: id,
    ...httpBodies.invitationUpdate.properties,
  }),
  "invitation.revoke": object({ invitationId: id }),
  "admin.diagnostics": empty,
  "admin.audit": object({ before: optional(int(1, Number.MAX_SAFE_INTEGER)) }),
  "server.settings": object({ name: optional(displayName) }),
  "message.send": object({
    channelId: id,
    text: text(8192, 0),
    html: richMessageHtml,
    replyTo: optional(id),
    mentions: messageMentions,
    stickerId: optional(id),
  }),
  "message.history": object({
    channelId: id,
    before: optional(int(1, Number.MAX_SAFE_INTEGER)),
    beforeId: optional(id),
  }),
  "message.context": object({ channelId: id, messageId: id }),
  "message.pins": object({
    channelId: id,
    before: optional(object({ id, pinnedAt: int(1, Number.MAX_SAFE_INTEGER) })),
  }),
  "message.pin": object({ channelId: id, messageId: id, pinned: t.Boolean() }),
  "emoji.list": object({ after: optional(id) }),
  "emoji.rename": object({ id, name: text(32) }),
  "emoji.delete": object({ id }),
  "message.react": object({
    channelId: id,
    messageId: id,
    emoji: t.Union([text(32), t.String({ pattern: customReaction.source })]),
    reacted: t.Boolean(),
  }),
  "message.search": object({
    channelId: id,
    query: t.String({ minLength: 3, maxLength: 100, pattern: "\\S" }),
    before: optional(
      object({ id, createdAt: int(1, Number.MAX_SAFE_INTEGER) }),
    ),
  }),
  "message.delete": object({ messageId: id }),
  "direct.peer": object(directAccount),
  "direct.block": object({ ...directAccount, blocked: t.Boolean() }),
  "direct.contactChallenge": object({ ...directAccount, nonce: base64url(43) }),
  "direct.contactProof": object({
    nonce: base64url(43),
    signature: base64url(86),
  }),
  "direct.inbox": empty,
  "direct.history": object({
    ...directAccount,
    before: optional(directCursor),
  }),
  "direct.send": object({
    ...directAccount,
    id,
    nonce: base64url(16),
    ciphertext: base64url(23, 10944),
    signature: base64url(86),
  }),
  "message.edit": object({
    messageId: id,
    text: text(8192, 0),
    html: richMessageHtml,
    mentions: messageMentions,
  }),
  "direct.edit": object({
    ...directAccount,
    id,
    nonce: base64url(16),
    ciphertext: base64url(23, 10944),
    signature: base64url(86),
  }),
  "direct.delete": object({ ...directAccount, id }),
  "direct.pending": empty,
  "direct.ack": object({ ids: list(id, 100, 1) }),
  "chat.typing": t.Union([
    object({ channelId: id }),
    object({ accountId: id }),
  ]),
  "direct.poke": object({
    ...directAccount,
    message: optional(
      t.String({
        maxLength: pokeMaxLength,
        pattern: "^[^\\u0000-\\u001f\\u007f]*$",
      }),
    ),
  }),
  "activity.list": empty,
  "activity.create": object({
    channelId: id,
    gameId: activityGameId,
    settings: optional(t.Unknown()),
  }),
  "activity.join": activityId,
  "activity.spectate": activityId,
  "activity.leave": activityId,
  "activity.configure": object({ activityId: id, settings: t.Unknown() }),
  "activity.ready": object({ activityId: id, ready: t.Boolean() }),
  "activity.start": activityId,
  "activity.action": object({
    activityId: id,
    revision: int(0, Number.MAX_SAFE_INTEGER),
    actionId: t.String({ pattern: "^[A-Za-z0-9_-]{8,64}$" }),
    action: t.Unknown(),
  }),
  "activity.state.get": activityId,
  "activity.data.get": object({
    activityId: id,
    revision: optional(int(0, Number.MAX_SAFE_INTEGER)),
    offset: int(0, 20000),
  }),
  "activity.signal": object({ activityId: id, signal: t.Unknown() }),
  "activity.rematch": activityId,
  "activity.end": activityId,
  "media.key": object({
    keys: list(object({ connectionId: id, generation: int(0, 4294967295), ciphertext: base64url(59), signature: base64url(86) }), 1024, 1),
  }),
  "media.capabilities": object({ kind: optional(t.Literal("video")) }),
  "media.transport.create": object({
    direction: t.UnionEnum(["send", "receive"]),
    forceTcp: optional(t.Boolean()),
    kind: optional(t.Literal("video")),
    videoSource: optional(t.Literal("camera")),
    whisperChannelId: optional(id),
    whisperPassword: optional(text(128)),
  }),
  "media.transport.connect": object({ transportId: id, dtlsParameters }),
  "media.transport.close": transportId,
  "media.transport.stats": transportId,
  "media.ice.restart": transportId,
  "media.producers": empty,
  "media.producer.create": object({
    transportId: id,
    kind: t.UnionEnum(["audio", "video"]),
    rtpParameters,
  }),
  "media.producer.pause": producerId,
  "media.producer.resume": producerId,
  "media.producer.close": producerId,
  "media.consumer.create": object({
    transportId: id,
    producerId: id,
    rtpCapabilities,
  }),
  "media.consumer.pause": consumerId,
  "media.consumer.resume": consumerId,
  "media.consumer.close": consumerId,
};
export type RequestType = keyof typeof payloads;
export type Request = {
  [Name in RequestType]: {
    version: 1;
    id: number;
    type: Name;
    payload: (typeof payloads)[Name]["static"];
  };
}[RequestType];
export const envelope = object({
  version: int(1, 100000),
  id: requestId,
  type: text(64),
  payload: t.Unknown(),
});
const envelopeValidator = getSchemaValidator(envelope, { normalize: false })!;
const validators = Object.fromEntries(
  Object.entries(payloads).map(([name, schema]) => [
    name,
    getSchemaValidator(schema, { normalize: false })!,
  ]),
);
export function decode(message: unknown): Request {
  if (!envelopeValidator.Check(message)) fail("INVALID_REQUEST");
  const { version, type, payload } = message as typeof envelope.static;
  if (version !== 1) fail("VERSION_UNSUPPORTED");
  if (!Object.hasOwn(validators, type) || !validators[type]!.Check(payload))
    fail("INVALID_REQUEST");
  return message as Request;
}
/** Negotiated in `connection.authenticate`. Version 2 references roles by ID. */
export const version = 2;
