import type { Account } from "../../modules/auth";
import type { WhisperRoute } from "../../modules/media";
import type { Request } from "../../protocol";
import { fail, RateLimit } from "../../security/errors";
import { videoPermissions } from "../constants";
import type { Hub } from "../hub";
import type { Peer } from "../types";

type MediaRequest = Extract<Request, { type: `media.${string}` }>;

/** `media.*` requests: WebRTC transports, producers and consumers for voice, video and whispers. */
export class VoiceMedia {
  private readonly requestRate: RateLimit;
  private readonly iceRestartRate: RateLimit;

  constructor(private readonly hub: Hub) {
    this.requestRate = new RateLimit(hub.config.limits.media_per_minute);
    this.iceRestartRate = new RateLimit(hub.config.limits.ice_restarts_per_minute);
  }

  async handle(peer: Peer, actor: Account, request: MediaRequest) {
    const { hub } = this;
    this.requestRate.take(actor.id);
    if (request.type === "media.ice.restart") this.iceRestartRate.take(actor.id);
    const whisper = request.type === "media.transport.create" ? await this.whisperRoute(peer, actor, request.payload) : undefined;
    // Media setup can yield, so the media layer calls this again before each step.
    const authorize = (send?: "audio" | keyof typeof videoPermissions, receive?: boolean) => {
      const current = hub.verify(peer);
      const channel = hub.joinedChannel(peer);
      if (!hub.canJoin(peer, channel)) fail("FORBIDDEN");
      if (send) {
        if (!hub.canSpeak(peer, channel)) fail("FORBIDDEN");
        if (send !== "audio") hub.permissions.require(current, videoPermissions[send], channel);
        if ((send === "audio" && peer.muted) || peer.adminMuted || peer.placementMuted || peer.deafened || peer.adminDeafened || peer.afk) fail("FORBIDDEN");
      }
      if (receive && (peer.deafened || peer.adminDeafened || peer.afk)) fail("FORBIDDEN");
    };
    return hub.media.handle(peer, request, authorize, (route) => hub.canWhisper(peer, route), whisper);
  }

  /** A send transport may whisper to another channel the speaker may speak in, with its password when it has one. */
  private async whisperRoute(peer: Peer, actor: Account,
    { whisperChannelId, whisperPassword, kind, direction }: Extract<MediaRequest, { type: "media.transport.create" }>["payload"]) {
    if (whisperPassword !== undefined && !whisperChannelId) fail("INVALID_REQUEST");
    if (!whisperChannelId) return undefined;
    if (kind || direction !== "send") fail("INVALID_REQUEST");
    const channel = this.hub.catalog.get(whisperChannelId);
    if (!channel) fail("FORBIDDEN");
    const whisper: WhisperRoute = { channelId: channel.id, passwordHash: channel.passwordHash };
    if (!this.hub.canWhisper(peer, whisper)) fail("FORBIDDEN");
    const { passwordHash } = whisper;
    if (passwordHash && (!whisperPassword || !await this.hub.password(actor.id, () => Bun.password.verify(whisperPassword, passwordHash)))) {
      fail("FORBIDDEN");
    }
    return whisper;
  }
}
