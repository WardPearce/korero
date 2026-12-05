import { audit } from "../../database";
import type { Account } from "../../modules/auth";
import { fail, RateLimit } from "../../security/errors";
import type { Hub } from "../hub";
import type { Peer } from "../types";

/**
 * Requests to talk and moderators' temporary grants. Both live on the connection and end when it leaves
 * the channel; grants may also expire or be revoked.
 */
export class TalkPower {
  private readonly requestRate = new RateLimit(6);

  constructor(private readonly hub: Hub) {}

  /** Asks to talk where the connection may speak but lacks the talk power. */
  request(peer: Peer, message = "") {
    const { hub } = this;
    const channel = hub.joinedChannel(peer);
    if (!hub.permissions.allowed(peer.account!, "speak", channel) || hub.hasTalkPower(peer, channel)) fail("FORBIDDEN");
    this.requestRate.take(peer.account!.id);
    peer.talkRequest = { message: message.trim(), requestedAt: Date.now() };
    hub.memberChanged(peer);
  }

  cancelRequest(peer: Peer) {
    if (!peer.talkRequest) return;
    peer.talkRequest = null;
    this.hub.memberChanged(peer);
  }

  /** Lets the connection speak in its current channel until it leaves, the grant is revoked, or it expires. */
  grant(actor: Account, connectionId: string, expiresInSeconds?: number | null) {
    const target = this.target(actor, connectionId);
    const expiresAt = expiresInSeconds ? Date.now() + expiresInSeconds * 1000 : null;
    target.talkGrant = { channelId: target.channelId!, expiresAt, actorId: actor.id };
    target.talkRequest = null;
    audit(this.hub.db, actor.id, "talk.granted", target.account!.id, { channelId: target.channelId, expiresAt });
    this.changed(target);
  }

  revoke(actor: Account, connectionId: string) {
    const target = this.target(actor, connectionId);
    if (!target.talkGrant) return;
    target.talkGrant = null;
    audit(this.hub.db, actor.id, "talk.revoked", target.account!.id, { channelId: target.channelId });
    this.changed(target);
  }

  dismiss(actor: Account, connectionId: string) {
    const target = this.target(actor, connectionId);
    if (!target.talkRequest) return;
    target.talkRequest = null;
    audit(this.hub.db, actor.id, "talk.request_dismissed", target.account!.id, { channelId: target.channelId });
    this.hub.memberChanged(target);
  }

  /** Ends grants whose time has passed. Runs every server tick. */
  expire(now: number) {
    for (const group of this.hub.connections.online.values()) {
      for (const peer of group) {
        const expiresAt = peer.talkGrant?.expiresAt;
        if (expiresAt == null || expiresAt > now) continue;
        peer.talkGrant = null;
        this.changed(peer);
      }
    }
  }

  /** Stops media the connection may no longer send and tells the channel about its new talk state. */
  private changed(peer: Peer) {
    const before = peer.canTalk;
    // `recheck` already tells the channel when the talk check flips.
    this.hub.recheck(peer);
    if (peer.canTalk === before) this.hub.memberChanged(peer);
  }

  /** A connection in a voice channel the actor may grant talk power in, ranked below the actor. */
  private target(actor: Account, connectionId: string): Peer {
    const { hub } = this;
    const target = hub.connections.find(connectionId);
    hub.permissions.require(actor, "grantTalkPower", hub.joinedChannel(target));
    hub.permissions.requireSubordinate(actor, target.account!);
    return target;
  }
}
