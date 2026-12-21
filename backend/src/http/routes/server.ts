import { version as serverVersion } from "../../../package.json";
import { customEmojiMaxSide, customStickerMaxSide, version } from "../../protocol";
import { router, type HttpContext } from "../context";

/** Health checks and what the server supports, for clients deciding how to connect. */
export function serverRoutes({ config, auth, media, realtime, info, bearer }: HttpContext) {
  const { limits } = config;
  const customEmojiInfo = { customEmojis: true, customEmojiLimits: {
    emojiBytes: limits.custom_emoji_bytes, stickerBytes: limits.custom_sticker_bytes,
    emojiSide: customEmojiMaxSide, stickerSide: customStickerMaxSide,
    storageBytes: limits.stored_custom_emoji_bytes, count: limits.custom_emoji_count } } as const;

  return router()
    .get("/health", () => ({ status: "ok" }))
    .get("/ready", ({ set }) => {
      if (!media.ready) set.status = 503;
      return { status: media.ready ? "ready" : "unavailable" };
    })
    .get("/api/v1/server/info", () => ({ ...info, name: config.server.name, version: serverVersion, protocolVersions: [version],
      registration: config.server.registration, setupRequired: !auth.hasOwner(),
      ...auth.ownerRecoveryPending() ? { ownerRecovery: true } : {}, identityAuthentication: true,
      identityEnrollment: true, channelBackgrounds: true, channelIcons: true, channelPermissions: true, serverAdministration: true,
      extendedServerAdministration: true,
      passwordRequired: auth.passwordRequired(),
      invitationPasswordBypass: true, bannerImageUrl: realtime.bannerImageUrl,
      screenSharing: true, richChat: true, channelAudioQuality: true, profilePictures: true, typingIndicators: true, talkPower: true, voiceE2ee: true,
      ...config.activities.enabled ? { activities: true } : {},
      maxWebSocketBytes: limits.websocket_bytes, maxAttachmentBytes: realtime.maxAttachmentBytes, ...customEmojiInfo }))
    .get("/api/v1/server/capabilities", ({ request }) => {
      // Signed-in clients also receive the ICE servers.
      const access = request.headers.get("authorization");
      if (access) bearer(request);
      return { protocolVersions: [version], websocketPath: "/api/v1/ws", audio: "opus", targetAudioBitrate: realtime.targetAudioBitrate,
        heartbeatSeconds: 25, maxWebSocketBytes: limits.websocket_bytes,
        udp: config.media.enable_udp, tcp: config.media.enable_tcp, textPersistence: config.messaging.persistence,
        ...customEmojiInfo,
        ...(access ? { iceServers: config.media.ice_servers } : {}) };
    });
}
