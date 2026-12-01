import { Elysia, t } from "elysia";
import { isIP, SocketAddress } from "node:net";
import type { Config } from "./config";
import type { Auth } from "./modules/auth";
import type { HostedAccounts } from "./modules/hosted-accounts";
import type { Media } from "./modules/media";
import { fxTwitterApi, LinkPreviews, maxPreviewUrlLength } from "./modules/link-previews";
import type { Realtime } from "./modules/realtime";
import { attachmentDataLength, auditQuery, bytesPerMiB, customEmojiMaxSide, customStickerMaxSide, httpBodies, id, maxAttachmentsPerMessage, maxProfilePictureBytes, maxSupportedAttachmentMiB, payloads, version } from "./protocol";
import { errorResponse, fail, ProtocolError, RateLimit } from "./security/errors";
import { version as serverVersion } from "../package.json";

const normalizeIp = (address: string) => {
  const unwrapped = address.startsWith("::ffff:") && isIP(address.slice(7)) === 4 ? address.slice(7) : address;
  return SocketAddress.parse(isIP(unwrapped) === 6 ? `[${unwrapped}]:0` : `${unwrapped}:0`)?.address ?? "unknown";
};

// IPv6 hosts usually control a whole /64, so rate limits treat one as a single client.
export function clientKey(address: string) {
  if (isIP(address) !== 6) return address;
  let text = address;
  const embedded = text.match(/(\d+)\.(\d+)\.(\d+)\.(\d+)$/);
  if (embedded) {
    const [a, b, c, d] = embedded.slice(1).map(Number) as [number, number, number, number];
    text = text.slice(0, -embedded[0].length) + `${((a << 8) | b).toString(16)}:${((c << 8) | d).toString(16)}`;
  }
  const [head = "", tail] = text.split("::");
  const left = head ? head.split(":") : [];
  const right = tail ? tail.split(":") : [];
  const groups = tail === undefined ? left : [...left, ...Array<string>(8 - left.length - right.length).fill("0"), ...right];
  return groups.slice(0, 4).map((group) => parseInt(group, 16).toString(16)).join(":") + "::/64";
}

// Default limit for JSON request bodies.
const requestBodyLimit = 393728;

// Allow worst-case JSON escaping of the caption, formatting and filename.
/** One upload carries up to `maxAttachmentsPerMessage` files of `bytes` each, plus the caption and file names. */
const attachmentBodyLimit = (bytes: number) => attachmentDataLength(bytes) * maxAttachmentsPerMessage + 262144;
/** The largest upload either kind allows, plus the JSON around it. */
const emojiBodyLimit = (limits: Config["limits"]) =>
  attachmentDataLength(Math.max(limits.custom_emoji_bytes, limits.custom_sticker_bytes)) + 256;
const pictureBodyLimit = attachmentDataLength(maxProfilePictureBytes) + 256;

async function readBoundedJson(request: Request, limit: number, tooLarge: () => never, allowEmpty = false) {
  if (Number(request.headers.get("content-length")) > limit) tooLarge();
  if (!request.body && allowEmpty) return {};
  const reader = request.body?.getReader() ?? fail("INVALID_REQUEST");
  const decoder = new TextDecoder("utf-8", { fatal: true });
  let length = 0;
  let body = "";
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      length += value.byteLength;
      if (length > limit) {
        void reader.cancel().catch(() => {});
        tooLarge();
      }
      body += decoder.decode(value, { stream: true });
    }
    body += decoder.decode();
    return allowEmpty && !body.trim() ? {} : JSON.parse(body);
  } finally {
    reader.releaseLock();
  }
}

const hostedAccountPath = "/api/v1/hosted-account/";
const hostedRegisterPath = hostedAccountPath + "register";
const hostedLoginPath = hostedAccountPath + "login";
const hostedUpdatePath = hostedAccountPath + "update";
const hostedRecoverySetupPath = hostedAccountPath + "recovery/setup";
const hostedRecoveryReadPath = hostedAccountPath + "recovery/read";
const hostedResetPath = hostedAccountPath + "recovery/reset";
const hostedWrite = (path: string, method: string) =>
  method === "POST" && (path === hostedRegisterPath || path === hostedUpdatePath || path === hostedResetPath);
const maxEncryptedAccountLength = 4 * 1024 * 1024;
const jsonBodyLimit = (path: string, method: string) =>
  hostedWrite(path, method)
    ? maxEncryptedAccountLength + 256 : requestBodyLimit;
const hostedUsername = t.String({ pattern: "^[a-z0-9][a-z0-9_.-]{3,31}$" });
const hostedCredential = t.String({ pattern: "^[A-Za-z0-9_-]{43}$" });
const hostedCredentials = { username: hostedUsername, credential: hostedCredential };
const hostedRecoveryCredentials = { username: hostedUsername, recoveryCredential: hostedCredential };
const hostedRevision = t.Integer({ minimum: 1, maximum: Number.MAX_SAFE_INTEGER - 1 });
const encryptedData = t.String({ pattern: "^[A-Za-z0-9_-]+$", minLength: 40, maxLength: maxEncryptedAccountLength });

export function createApp(config: Config, auth: Auth, hostedAccounts: HostedAccounts, media: Media, realtime: Realtime,
  info: { serverId: string; fingerprint?: string }) {
  const upgrades = new RateLimit(config.limits.upgrades_per_minute);
  const authentication = new RateLimit(config.limits.auth_per_minute);
  const registration = new RateLimit(config.limits.registration_per_minute);
  const globalAuth = new RateLimit(Math.max(240, config.limits.auth_per_minute * 8, config.server.max_users * 4), 1);
  const attachmentRequests = new RateLimit(config.limits.attachment_uploads_per_minute);
  const attachmentDownloads = new RateLimit(config.limits.attachment_downloads_per_minute);
  const linkPreviewRequests = new RateLimit(config.limits.link_previews_per_minute);
  const linkPreviews = new LinkPreviews(config.messaging.link_previews,
    { xApi: config.messaging.x_post_previews ? fxTwitterApi : undefined });
  const connectionInfoRequests = new RateLimit(30);
  const profilePictureUpdates = new RateLimit(10);
  const profilePictureDownloads = new RateLimit(300);
  const customEmojiUploads = new RateLimit(config.limits.custom_emoji_uploads_per_minute);
  const customEmojiDownloads = new RateLimit(600);
  const attachmentUploadsInProgress = new Set<string>();
  const hostedWritesBySource = new Map<string, number>();
  const hostedWriteLimit = config.limits.hosted_account_requests_concurrent;
  const hostedWritesPerSource = Math.max(1, Math.floor(hostedWriteLimit / 4));
  let hostedWritesInProgress = 0;
  const attachmentPath = "/api/v1/chat/attachments";
  const directAttachmentPath = "/api/v1/direct/attachments";
  const uploadPaths = new Set([attachmentPath, directAttachmentPath]);
  const picturePath = "/api/v1/account/picture";
  const emojiPath = "/api/v1/emojis";
  const customEmojiInfo = { customEmojis: true, customEmojiLimits: {
    emojiBytes: config.limits.custom_emoji_bytes, stickerBytes: config.limits.custom_sticker_bytes,
    emojiSide: customEmojiMaxSide, stickerSide: customStickerMaxSide,
    storageBytes: config.limits.stored_custom_emoji_bytes, count: config.limits.custom_emoji_count } } as const;
  const proxyIps = new Set(config.server.trusted_proxies.map(normalizeIp));
  const origins = new Set(config.server.origins);
  // The client is the rightmost forwarded address that is not a trusted proxy. Entries to its
  // left were supplied by the client and are ignored.
  function source(request: Request, direct: string) {
    if (!proxyIps.has(direct)) return clientKey(direct);
    const hops = (request.headers.get("x-forwarded-for") ?? "").split(",").map((hop) => hop.trim()).filter(Boolean);
    for (let index = hops.length - 1; index >= 0; index--) {
      const hop = hops[index]!;
      if (!isIP(hop)) break;
      const address = normalizeIp(hop);
      if (!proxyIps.has(address)) return clientKey(address);
    }
    return clientKey(direct);
  }
  const app = new Elysia({
    name: "voice-api",
    normalize: false,
    serve: { maxRequestBodySize: attachmentBodyLimit(maxSupportedAttachmentMiB * bytesPerMiB), idleTimeout: 30 },
    websocket: { maxPayloadLength: config.limits.websocket_bytes,
      idleTimeout: 60, backpressureLimit: 262144, closeOnBackpressureLimit: true, perMessageDeflate: false },
  });
  const ip = (request: Request) => normalizeIp(app.server?.requestIP(request)?.address ?? "");
  const clientIp = (request: Request) => source(request, ip(request));
  const limit = (request: Request, register = false) => {
    const client = clientIp(request);
    (register ? registration : authentication).take(client);
    globalAuth.take("auth");
    return client;
  };
  const bearer = (request: Request) => auth.access(request.headers.get("authorization"));
  const manageSettings = (request: Request) => realtime.authorize(bearer(request).accountId, "manageSettings");
  const manageInvitations = (request: Request) => realtime.authorize(bearer(request).accountId, "manageInvitations");
  const parseAttachment = async ({ request }: { request: Request }) => {
    const { accountId } = bearer(request);
    attachmentRequests.take(accountId);
    if (attachmentUploadsInProgress.has(accountId) || attachmentUploadsInProgress.size >= config.limits.attachment_uploads_concurrent) fail("RATE_LIMITED");
    attachmentUploadsInProgress.add(accountId);
    try {
      return await readBoundedJson(request, attachmentBodyLimit(realtime.maxAttachmentBytes), () => realtime.attachmentTooLarge());
    } finally {
      attachmentUploadsInProgress.delete(accountId);
    }
  };
  return app
    .onRequest(({ request, set }) => {
      const path = new URL(request.url).pathname.replace(/\/$/, "");
      if (path === "/health" || path === "/ready") return;
      if (config.tls.mode === "proxy" && !proxyIps.has(ip(request))) fail("FORBIDDEN");
      set.headers["cache-control"] = "no-store";
      set.headers["x-content-type-options"] = "nosniff";
      const origin = request.headers.get("origin");
      if (path.startsWith(hostedAccountPath)) {
        // These routes use explicit credentials and are usable from any Korero client origin.
        set.headers["access-control-allow-origin"] = "*";
        if (request.method === "OPTIONS") {
          set.headers["access-control-allow-methods"] = "POST, OPTIONS";
          set.headers["access-control-allow-headers"] = "content-type";
          return new Response(null, { status: 204, headers: set.headers as HeadersInit });
        }
      } else if (origin && origin !== new URL(request.url).origin) {
        if (!origins.has(origin)) fail("FORBIDDEN");
        set.headers["access-control-allow-origin"] = origin;
        set.headers.vary = "Origin";
        if (request.method === "OPTIONS") {
          set.headers["access-control-allow-methods"] = "GET, POST, PATCH, DELETE, OPTIONS";
          set.headers["access-control-allow-headers"] = "authorization, content-type";
          return new Response(null, { status: 204, headers: set.headers as HeadersInit });
        }
      }
      if (hostedWrite(path, request.method) || (request.method === "POST" &&
          (path === hostedLoginPath || path === hostedRecoverySetupPath || path === hostedRecoveryReadPath))) {
        if (path === hostedRegisterPath) hostedAccounts.requireOpenRegistration();
        limit(request, path === hostedRegisterPath);
      }
      if ((!uploadPaths.has(path) || request.method !== "POST") && (path !== emojiPath || request.method !== "POST") &&
          Number(request.headers.get("content-length")) > jsonBodyLimit(path, request.method)) fail("LIMIT");
    })
    // Bound every body by bytes read, not by the client's content-length, before it is parsed.
    // Attachment and profile picture routes authenticate first and apply their own limits.
    .onParse(async ({ request }) => {
      const path = new URL(request.url).pathname.replace(/\/$/, "");
      if ((uploadPaths.has(path) && request.method === "POST") || (path === picturePath && request.method === "PATCH") ||
          (path === emojiPath && request.method === "POST")) return;
      const bodyLimit = jsonBodyLimit(path, request.method);
      if (!hostedWrite(path, request.method)) return readBoundedJson(request, bodyLimit, () => fail("LIMIT"), true);
      const client = clientIp(request);
      const active = hostedWritesBySource.get(client) ?? 0;
      if (active >= hostedWritesPerSource || hostedWritesInProgress >= hostedWriteLimit) fail("RATE_LIMITED");
      hostedWritesBySource.set(client, active + 1);
      hostedWritesInProgress++;
      try {
        return await readBoundedJson(request, bodyLimit, () => fail("LIMIT"), true);
      } finally {
        hostedWritesInProgress--;
        const remaining = hostedWritesBySource.get(client)! - 1;
        if (remaining) hostedWritesBySource.set(client, remaining);
        else hostedWritesBySource.delete(client);
      }
    })
    .onError(({ code, error, set }) => {
      const parseCause = code === "PARSE" && error.cause instanceof ProtocolError ? error.cause : undefined;
      const response = code === "NOT_FOUND" ? errorResponse(new ProtocolError("NOT_FOUND")) :
        code === "VALIDATION" || code === "PARSE" && !parseCause ? { status: 400, error: { code: "INVALID_REQUEST", message: "Invalid request" } } :
        errorResponse(parseCause ?? error);
      set.status = response.status;
      return { error: response.error };
    })
    .get("/health", () => ({ status: "ok" }))
    .get("/ready", ({ set }) => {
      if (!media.ready) set.status = 503;
      return { status: media.ready ? "ready" : "unavailable" };
    })
    .get("/api/v1/server/info", () => ({ ...info, name: config.server.name, version: serverVersion, protocolVersions: [version],
      registration: config.server.registration, setupRequired: !auth.hasOwner(), identityAuthentication: true,
      identityEnrollment: true, channelBackgrounds: true, channelIcons: true, channelPermissions: true, serverAdministration: true, extendedServerAdministration: true,
      passwordRequired: auth.passwordRequired(),
      invitationPasswordBypass: true, bannerImageUrl: realtime.bannerImageUrl,
      screenSharing: true, richChat: true, channelAudioQuality: true, profilePictures: true, typingIndicators: true,
      maxWebSocketBytes: config.limits.websocket_bytes, maxAttachmentBytes: realtime.maxAttachmentBytes, ...customEmojiInfo }))
    .get("/api/v1/server/capabilities", ({ request }) => {
      const access = request.headers.get("authorization");
      if (access) bearer(request);
      return { protocolVersions: [version], websocketPath: "/api/v1/ws", audio: "opus", targetAudioBitrate: realtime.targetAudioBitrate,
        heartbeatSeconds: 25, maxWebSocketBytes: config.limits.websocket_bytes,
        udp: config.media.enable_udp, tcp: config.media.enable_tcp, textPersistence: config.messaging.persistence,
        ...customEmojiInfo,
        ...(access ? { iceServers: config.media.ice_servers } : {}) };
    })
    .post(hostedRegisterPath, ({ body, set }) => {
      // Account hosting is governed only by [remote-account-host], not the server password or registration policy.
      const account = hostedAccounts.register(body.username, body.credential, body.encryptedData);
      set.status = 201;
      return account;
    }, { body: t.Object({ ...hostedCredentials, encryptedData }, { additionalProperties: false }) })
    .post(hostedLoginPath, ({ body }) => hostedAccounts.read(body.username, body.credential),
      { body: t.Object(hostedCredentials, { additionalProperties: false }) })
    .post(hostedUpdatePath, ({ body }) => hostedAccounts.update(body.username, body.credential, body.revision, body.encryptedData),
      { body: t.Object({ ...hostedCredentials, encryptedData, revision: hostedRevision }, { additionalProperties: false }) })
    .post(hostedRecoverySetupPath, ({ body }) => hostedAccounts.setRecovery(body.username, body.credential, body.recoveryCredential, body.wrappedKey),
      { body: t.Object({ ...hostedCredentials, recoveryCredential: hostedCredential,
        wrappedKey: t.String({ pattern: "^[A-Za-z0-9_-]{95}$" }) }, { additionalProperties: false }) })
    .post(hostedRecoveryReadPath, ({ body }) => hostedAccounts.readRecovery(body.username, body.recoveryCredential),
      { body: t.Object(hostedRecoveryCredentials, { additionalProperties: false }) })
    .post(hostedResetPath, ({ body }) => hostedAccounts.resetPassword(body.username, body.recoveryCredential, body.newCredential, body.revision, body.encryptedData),
      { body: t.Object({ ...hostedRecoveryCredentials, newCredential: hostedCredential, encryptedData, revision: hostedRevision },
        { additionalProperties: false }) })
    .post("/api/v1/auth/identity/challenge", ({ request, body }) => {
      const client = limit(request);
      return auth.challengeIdentity(client, info.serverId, body.operation, body.publicKey, body.deviceName, body.origin);
    }, { body: httpBodies.identityChallenge })
    .post("/api/v1/auth/identity/login", ({ request, body }) => {
      limit(request);
      return auth.loginIdentity(clientIp(request), info.serverId, body.id, body.signature, body.password);
    }, { body: httpBodies.identityProof })
    .post("/api/v1/auth/register", async ({ request, body, set }) => {
      limit(request, true);
      const identity = auth.proveEnrollment(info.serverId, "register", body.deviceName, body.identity);
      const result = await auth.register(clientIp(request), body.displayName.trim(), body.deviceName.trim(), identity, body.invitation, body.password);
      set.status = 201;
      return result;
    }, { body: httpBodies.register })
    .post("/api/v1/auth/refresh", ({ request, body }) => auth.refresh(body.refreshToken, () => limit(request)),
      { body: httpBodies.refresh })
    .post("/api/v1/auth/logout", ({ request }) => {
      const session = bearer(request);
      auth.revoke(session.accountId, session.id);
      return {};
    })
    .post("/api/v1/auth/logout-all", ({ request }) => {
      const session = bearer(request);
      auth.revoke(session.accountId);
      return {};
    })
    .post("/api/v1/auth/connection-ticket", ({ request }) => {
      let session;
      try { session = bearer(request); }
      catch (error) {
        if (error instanceof ProtocolError && error.code === "AUTH_FAILED") limit(request);
        throw error;
      }
      return auth.ticket(session);
    })
    .get("/api/v1/account", ({ request }) => auth.account(bearer(request).accountId))
    .get("/api/v1/connections/:id", ({ request, params }) => {
      const session = bearer(request);
      connectionInfoRequests.take(session.accountId);
      return realtime.connectionInfo(session, params.id);
    }, {
      params: t.Object({ id }),
      response: { 200: t.Object({
        displayName: t.String(), channelName: t.Nullable(t.String()),
        connectedSeconds: t.Integer({ minimum: 0 }), latencyMs: t.Nullable(t.Integer({ minimum: 0 })),
      }, { additionalProperties: false }) },
    })
    .post(attachmentPath, ({ request, body }) => realtime.uploadAttachment(bearer(request), body), {
      body: httpBodies.attachmentUpload,
      parse: parseAttachment,
    })
    .post(directAttachmentPath, ({ request, body }) => realtime.uploadDirectAttachment(bearer(request), body), {
      body: httpBodies.directAttachmentUpload,
      parse: parseAttachment,
    })
    .post(emojiPath, ({ request, body }) => realtime.uploadCustomEmoji(bearer(request), body), {
      body: httpBodies.customEmojiUpload,
      parse: ({ request }) => {
        customEmojiUploads.take(bearer(request).accountId);
        return readBoundedJson(request, emojiBodyLimit(config.limits), () => fail("LIMIT"));
      },
    })
    .get(emojiPath, ({ request }) => {
      customEmojiDownloads.take(bearer(request).accountId);
      return { customEmojis: realtime.customEmojiCatalog() };
    })
    .get(emojiPath + "/:id", ({ request, set, params }) => {
      customEmojiDownloads.take(bearer(request).accountId);
      set.headers["cache-control"] = "private, max-age=31536000, immutable";
      return realtime.customEmojiImage(params.id);
    }, { params: t.Object({ id }) })
    .get("/api/v1/chat/attachments/:messageId", ({ request, params, query }) => {
      const session = bearer(request);
      attachmentDownloads.take(session.accountId);
      return realtime.downloadAttachment(session, query.connectionId, params.messageId, query.index ?? 0);
    }, { params: t.Object({ messageId: id }), query: t.Object({ connectionId: id,
      index: t.Optional(t.Numeric({ minimum: 0, maximum: maxAttachmentsPerMessage - 1, multipleOf: 1 })) }) })
    .get(directAttachmentPath + "/:messageId", ({ request, params, query }) => {
      const session = bearer(request);
      attachmentDownloads.take(session.accountId);
      return realtime.downloadDirectAttachment(session, query.connectionId, params.messageId, query.index ?? 0);
    }, { params: t.Object({ messageId: id }), query: t.Object({ connectionId: id,
      index: t.Optional(t.Numeric({ minimum: 0, maximum: maxAttachmentsPerMessage - 1, multipleOf: 1 })) }) })
    .get("/api/v1/chat/link-preview", async ({ request, query }) => {
      linkPreviewRequests.take(bearer(request).accountId);
      return { preview: await linkPreviews.preview(query.url) };
    }, { query: t.Object({ url: t.String({ minLength: 8, maxLength: maxPreviewUrlLength }) }) })
    .patch("/api/v1/account", ({ request, body }) => auth.updateAccount(bearer(request).accountId, body.displayName.trim()), { body: httpBodies.account })
    .patch(picturePath, ({ request, body }) => auth.updateProfilePicture(bearer(request).accountId, body.data), {
      body: httpBodies.profilePicture,
      parse: ({ request }) => {
        profilePictureUpdates.take(bearer(request).accountId);
        return readBoundedJson(request, pictureBodyLimit, () => fail("LIMIT"));
      },
    })
    .get("/api/v1/account/picture/:accountId", ({ request, params }) => {
      profilePictureDownloads.take(bearer(request).accountId);
      return auth.profilePicture(params.accountId);
    }, { params: t.Object({ accountId: id }) })
    .get("/api/v1/account/sessions", ({ request }) => auth.listSessions(bearer(request)))
    .delete("/api/v1/account/sessions/:id", ({ request, params }) => {
      auth.revoke(bearer(request).accountId, params.id);
      return {};
    }, { params: t.Object({ id }) })
    .post("/api/v1/admin/bootstrap", async ({ request, body, set }) => {
      limit(request);
      const identity = auth.proveEnrollment(info.serverId, "bootstrap", body.deviceName, body.identity);
      const result = await auth.bootstrap(clientIp(request), body.token, body.displayName.trim(), body.deviceName.trim(), identity, body.password);
      set.status = 201;
      return result;
    }, { body: httpBodies.bootstrap })
    .get("/api/v1/admin/accounts", ({ request, query }) => realtime.listAccounts(bearer(request).accountId, query),
      { query: t.Object({
        after: t.Optional(id),
        search: t.Optional(t.String({ maxLength: 100 })),
        role: t.Optional(id),
        status: t.Optional(t.Union([t.Literal("banned"), t.Literal("active")])),
      }) })
    .patch("/api/v1/admin/badges", ({ request, body }) =>
      realtime.setBadge(bearer(request).accountId, body.accountId, body.badge), { body: httpBodies.accountBadge })
    .post("/api/v1/admin/accounts/roles", ({ request, body }) =>
      realtime.addRole(auth.account(bearer(request).accountId), body.accountId, body.role), { body: payloads["role.add"] })
    .delete("/api/v1/admin/accounts/roles", ({ request, body }) =>
      realtime.removeRole(auth.account(bearer(request).accountId), body.accountId, body.role), { body: payloads["role.remove"] })
    .post("/api/v1/admin/roles", ({ request, body }) =>
      realtime.createRole(bearer(request).accountId, body.name.trim(), body.permissions, body.mentionable,
        body.badgeHidden), { body: httpBodies.roleCreate })
    .patch("/api/v1/admin/roles/definition", ({ request, body }) =>
      realtime.editRole(bearer(request).accountId, body.id, body), { body: httpBodies.roleEdit })
    .delete("/api/v1/admin/roles/definition", ({ request, body }) =>
      realtime.deleteRole(bearer(request).accountId, body.id), { body: httpBodies.deleteRole })
    .get("/api/v1/admin/audit", ({ request, query }) =>
      realtime.listAudit(bearer(request).accountId, query), { query: auditQuery })
    .get("/api/v1/admin/metrics", ({ request }) => realtime.metrics(bearer(request).accountId))
    .get("/api/v1/admin/preferences", ({ request }) => realtime.serverPreferences(bearer(request).accountId))
    .patch("/api/v1/admin/preferences", ({ request, body }) =>
      realtime.saveServerPreferences(bearer(request).accountId, body), { body: httpBodies.serverPreferences })
    .patch("/api/v1/admin/banner", ({ request, body }) =>
      realtime.setBanner(bearer(request).accountId, body.bannerImageUrl), { body: httpBodies.serverBanner })
    .get("/api/v1/channels/:id/permissions", ({ request, params }) =>
      realtime.channelPermissionTable(bearer(request).accountId, params.id), { params: t.Object({ id }) })
    .patch("/api/v1/channels/:id/permissions", ({ request, params, body }) =>
      realtime.setChannelPermissions(bearer(request).accountId, params.id, body),
      { params: t.Object({ id }), body: httpBodies.channelPermissions })
    .patch("/api/v1/channels/order", ({ request, body }) =>
      realtime.reorderChannel(bearer(request).accountId, body), { body: httpBodies.channelOrder })
    .get("/api/v1/admin/invitations", ({ request }) => ({ invitations: auth.invitations(manageInvitations(request), false) }))
    .get("/api/v1/admin/invitations/analytics", ({ request }) => auth.invitationAnalytics(manageInvitations(request)))
    .post("/api/v1/admin/invitations", ({ request, body: { expiresInSeconds, uses, expiresAt } }) =>
      auth.invitation(manageInvitations(request), expiresInSeconds, uses, expiresAt),
      { body: payloads["invitation.create"] })
    .patch("/api/v1/admin/invitations/:id", ({ request, params, body }) =>
      auth.updateInvitation(manageInvitations(request), params.id, body),
      { params: t.Object({ id }), body: httpBodies.invitationUpdate })
    .delete("/api/v1/admin/invitations/:id", ({ request, params }) => {
      auth.revokeInvitation(manageInvitations(request), params.id);
      return {};
    }, { params: t.Object({ id }) })
    .get("/api/v1/admin/password", ({ request }) => {
      manageSettings(request);
      return { passwordRequired: auth.passwordRequired(), passwordLocked: auth.passwordLocked };
    })
    .patch("/api/v1/admin/password", ({ request, body }) => {
      const authorize = () => manageSettings(request);
      authorize();
      return auth.setServerPassword(authorize, body.password);
    }, { body: httpBodies.serverPassword })
    .ws("/api/v1/ws", {
      upgrade: ({ request }) => { upgrades.take(clientIp(request)); },
      open: (ws) => realtime.open(ws.id, ws, source(ws.data.request, normalizeIp(ws.remoteAddress))),
      message: (ws, message) => realtime.receive(ws.id, message),
      close: (ws) => realtime.closed(ws.id),
    });
}

export type App = ReturnType<typeof createApp>;
