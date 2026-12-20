import { eq } from "drizzle-orm";
import { createHash, randomBytes, randomUUID } from "node:crypto";
import type { Config } from "../config";
import { audit, limitAuditInserts, pruneAudit, type Permission, type Store } from "../database";
import { accountIdentities, hearingRestrictions, speakingRestrictions } from "../database/schema";
import type { Auth, Session } from "../modules/auth";
import type { Media } from "../modules/media";
import { decode, version, type Request } from "../protocol";
import { errorResponse, fail, ProtocolError, RateLimit } from "../security/errors";
import { ChatAttachments } from "./chat/attachments";
import { ChatHistory } from "./chat/history";
import { ChatMessages } from "./chat/messages";
import { activeRequests, authenticationTimeoutMs, probeIntervalSeconds, probeTimeoutMs, replayByteLimit, replyWindow } from "./constants";
import { Hub } from "./hub";
import { handleRequest } from "./requests";
import { Activities } from "./services/activities";
import { Administration } from "./services/administration";
import { ChannelPermissions } from "./services/channel-permissions";
import { Channels } from "./services/channels";
import { Direct } from "./services/direct";
import { Emojis } from "./services/emojis";
import { Moderation } from "./services/moderation";
import { TalkPower } from "./services/talk-power";
import { Roles } from "./services/roles";
import { VoiceMedia } from "./services/voice-media";
import { snapshot } from "./snapshot";
import type { Peer, Socket } from "./types";

export type { AccountFilter } from "./types";

/**
 * The realtime server: WebSocket connections, presence, channels, chat and moderation.
 *
 * This class owns the connection lifecycle (authentication, request ordering, retries, keepalive and
 * the once-a-second sweep). The work itself lives in the services below, which share one `Hub`.
 */
export class Realtime {
  readonly hub: Hub;
  readonly roles: Roles;
  readonly channels: Channels;
  readonly channelPermissions: ChannelPermissions;
  readonly moderation: Moderation;
  readonly talkPower: TalkPower;
  readonly administration: Administration;
  readonly history: ChatHistory;
  readonly messages: ChatMessages;
  readonly attachments: ChatAttachments;
  readonly emojis: Emojis;
  readonly direct: Direct;
  readonly voiceMedia: VoiceMedia;
  readonly activities: Activities;
  private readonly requestRate: RateLimit;
  private readonly timer: ReturnType<typeof setInterval>;
  /** Seconds since the last once-a-minute sweep. */
  private tick = 0;

  constructor(private readonly db: Store, private readonly auth: Auth, private readonly media: Media, private readonly config: Config) {
    const hub = this.hub = new Hub(db, auth, media, config);
    this.roles = new Roles(hub);
    this.channels = new Channels(hub);
    this.channelPermissions = new ChannelPermissions(hub);
    this.moderation = new Moderation(hub);
    this.talkPower = new TalkPower(hub);
    this.administration = new Administration(hub);
    this.history = new ChatHistory(hub);
    this.messages = new ChatMessages(hub, this.history.stored);
    this.attachments = new ChatAttachments(hub, this.messages, this.history.stored);
    this.emojis = new Emojis(hub);
    this.direct = new Direct(hub);
    this.voiceMedia = new VoiceMedia(hub);
    this.activities = new Activities(hub);
    this.requestRate = new RateLimit(config.limits.websocket_requests_per_minute);
    limitAuditInserts(db, config.limits.audit_events);
    this.timer = setInterval(() => this.sweep(), 1000);

    auth.onRevoked = (ids) => {
      for (const peer of hub.connections.sockets.values()) if (peer.session && ids.has(peer.session.id)) hub.disconnect(peer, 4401, "Session revoked");
    };
    auth.onAccountChanged = (id) => hub.accountChanged(id);
    auth.onAccountCreated = () => hub.connections.invalidateAll();
    media.event = (channelId, type, payload, exceptPeerId) => {
      if (type === "channel.voiceActivity") {
        const { connectionId, speaking } = payload as { connectionId: string; speaking: boolean };
        const speaker = hub.connections.connected.get(connectionId);
        if (speaking && speaker) speaker.lastActiveAt = Date.now();
      }
      hub.connections.broadcast(hub.connections.memberships.get(channelId), type, payload,
        exceptPeerId ? hub.connections.connected.get(exceptPeerId) : undefined);
    };
    media.peerEvent = (peerId, type, payload) => {
      const peer = hub.connections.connected.get(peerId);
      if (peer) hub.connections.event(peer, type, payload);
    };
  }

  // Values the HTTP API reports

  get bannerImageUrl() { return this.hub.settings.bannerImageUrl; }
  get targetAudioBitrate() { return this.hub.settings.targetAudioBitrate; }
  get maxAttachmentBytes() { return this.hub.settings.maxAttachmentBytes; }

  /** Requires the permission server-wide and returns the account. */
  authorize(accountId: string, permission: Permission) {
    return this.hub.authorize(accountId, permission);
  }

  /**
   * Deletes the account and its messages from this server. Its connections close first so leaving channels is
   * recorded while the account still exists; the checks and deletion run without yielding, so nothing changes between.
   */
  deleteAccount(accountId: string) {
    const { hub } = this;
    if (this.auth.account(accountId).deletedAt) return;
    this.auth.requireDeletable(accountId);
    for (const peer of hub.connections.ofAccount(accountId)) hub.disconnect(peer, 4401, "Account deleted");
    this.auth.deleteAccount(accountId);
    hub.messagesPurged(accountId);
    hub.accountsRevision++;
    hub.connections.invalidateAll();
  }

  /** How long a connection has been open and its latency. Others' connections are visible to those who can see their channel. */
  connectionInfo(session: Session, connectionId: string) {
    const peer = this.hub.connections.find(connectionId);
    const channel = peer.channelId ? this.hub.catalog.get(peer.channelId) : undefined;
    const canSeeChannel = channel && this.hub.permissions.allowed(this.auth.account(session.accountId), "join", channel);
    if (peer.session?.id !== session.id && !canSeeChannel) fail("NOT_FOUND");
    return { displayName: peer.account!.displayName, channelName: canSeeChannel ? channel.name : null,
      connectedSeconds: Math.floor((performance.now() - peer.connectedAt) / 1000), latencyMs: peer.latencyMs };
  }

  // WebSocket lifecycle, called by the HTTP layer

  open(id: string, socket: Socket, source: string) {
    if (!this.hub.connections.admit(source)) {
      socket.close(4429, "Too many pending connections");
      return;
    }
    this.hub.connections.sockets.set(id, { id: randomUUID(), socket, source, session: null, account: null, channelId: null, membershipEpoch: 0,
      viewChannelId: null, voiceE2ee: false, identityKey: null, connectedAt: 0, latencyMs: null,
      afk: false, afkMessage: "", lastActiveAt: Date.now(),
      muted: false, deafened: false, adminMuted: false, adminDeafened: false, placedChannelId: null, placementMuted: false,
      talkGrant: null, talkRequest: null, canTalk: true,
      deadline: Date.now() + authenticationTimeoutMs, closed: false,
      pending: 0, queue: Promise.resolve(), latest: 0, replayBytes: 0, replies: new Map() });
  }

  /** Queues a message so each connection's requests are answered in order. */
  receive(id: string, message: unknown) {
    const peer = this.hub.connections.sockets.get(id);
    if (!peer || peer.closed) return;
    peer.pending++;
    if (peer.pending > this.config.limits.websocket_pending) { this.hub.disconnect(peer, 4429, "Too many pending requests"); return; }
    peer.queue = peer.queue.then(async () => {
      try { if (!peer.closed) await this.respond(peer, message); }
      finally { peer.pending--; }
    }).catch(() => this.hub.disconnect(peer, 1011, "Internal server error"));
  }

  closed(id: string) {
    const peer = this.hub.connections.sockets.get(id);
    if (peer) this.hub.disconnect(peer);
    this.hub.connections.sockets.delete(id);
  }

  receivedPong(id: string, data: Buffer) {
    const peer = this.hub.connections.sockets.get(id);
    if (!peer?.probe || peer.closed || !peer.probe.token.equals(data)) return;
    peer.latencyMs = Math.round(performance.now() - peer.probe.sentAt);
    peer.probe = undefined;
  }

  async close() {
    clearInterval(this.timer);
    this.activities.close();
    this.hub.messageSearch.close();
    const sockets = this.hub.connections.sockets;
    for (const peer of sockets.values()) {
      this.hub.disconnect(peer, 1001, "Server shutdown");
      peer.socket.terminate();
    }
    await Promise.all([...sockets.values()].map(({ queue }) => queue));
    sockets.clear();
  }

  /**
   * Answers one request. A retried request with the same ID and body gets the cached reply;
   * any other reused or older ID is a conflict.
   */
  private async respond(peer: Peer, message: unknown) {
    const candidate = typeof message === "object" && message !== null && "id" in message ? message.id : null;
    let id = typeof candidate === "number" && Number.isSafeInteger(candidate) && candidate > 0 ? candidate : 0;
    let digest: string | undefined;
    let response: unknown;
    try {
      this.requestRate.take(peer.account?.id ?? peer.id);
      const request = decode(message);
      id = request.id;
      digest = createHash("sha256").update(JSON.stringify(message)).digest("hex");
      const cached = peer.replies.get(id);
      if (cached?.digest === digest) { this.hub.connections.send(peer, cached.reply); return; }
      if (id <= peer.latest) fail("CONFLICT");
      peer.latest = id;
      response = { version: 1, id, type: "response", success: true, payload: await this.dispatch(peer, request) };
    } catch (error) {
      response = { version: 1, id, type: "response", success: false, error: errorResponse(error).error };
    }
    const serialized = JSON.stringify(response);
    const size = Buffer.byteLength(serialized);
    if (digest && !peer.replies.has(id) && peer.latest === id && size <= replayByteLimit) {
      peer.replies.set(id, { digest, reply: serialized, size });
      peer.replayBytes += size;
      while (peer.replies.size > replyWindow || peer.replayBytes > replayByteLimit) {
        const oldest = peer.replies.keys().next().value!;
        peer.replayBytes -= peer.replies.get(oldest)!.size;
        peer.replies.delete(oldest);
      }
    }
    this.hub.connections.send(peer, serialized);
    if (!peer.account) this.hub.disconnect(peer, 4401, "Authentication required");
  }

  private async dispatch(peer: Peer, request: Request) {
    if (request.type === "connection.authenticate") return this.authenticate(peer, request.payload);
    const actor = this.hub.verify(peer);
    if (activeRequests.has(request.type)) peer.lastActiveAt = Date.now();
    return handleRequest(this, peer, actor, request);
  }

  /** The first request on every connection: trades a single-use ticket for a session and returns the snapshot. */
  private authenticate(peer: Peer, { ticket, versions, features }: Extract<Request, { type: "connection.authenticate" }>["payload"]) {
    const { hub } = this;
    if (peer.account || peer.deadline <= Date.now()) fail("AUTH_FAILED");
    if (!versions.includes(version)) fail("VERSION_UNSUPPORTED");
    const session = this.auth.consumeTicket(ticket);
    if (this.moderation.isKicked(session.accountId)) {
      throw new ProtocolError("FORBIDDEN", "You were kicked from this server. Try again in a minute.");
    }
    const { online, connected } = hub.connections;
    const group = online.get(session.accountId) ?? new Set<Peer>();
    if (group.size >= this.config.limits.connections_per_account || !group.size && online.size >= this.config.server.max_users) fail("LIMIT");
    peer.session = session;
    peer.account = this.auth.account(session.accountId);
    peer.connectedAt = performance.now();
    peer.voiceE2ee = !!features?.includes("voiceE2ee");
    peer.identityKey = this.db.select({ publicKey: accountIdentities.publicKey }).from(accountIdentities)
      .where(eq(accountIdentities.accountId, session.accountId)).get()?.publicKey ?? null;
    // Server mutes and deafens outlast connections.
    peer.adminMuted = !!this.db.select({ accountId: speakingRestrictions.accountId }).from(speakingRestrictions)
      .where(eq(speakingRestrictions.accountId, session.accountId)).get();
    peer.adminDeafened = !!this.db.select({ accountId: hearingRestrictions.accountId }).from(hearingRestrictions)
      .where(eq(hearingRestrictions.accountId, session.accountId)).get();
    hub.connections.release(peer.source);
    group.add(peer);
    online.set(session.accountId, group);
    connected.set(peer.id, peer);
    this.probe(peer);
    audit(this.db, session.accountId, "connection.opened", null, { connectionId: peer.id });
    hub.presenceAccount(session.accountId, peer);
    return snapshot(hub, peer);
  }

  /** Sends a WebSocket ping to measure latency. */
  private probe(peer: Peer) {
    const token = randomBytes(8);
    peer.probe = { token, sentAt: performance.now() };
    if (peer.socket.ping(token) === 0) peer.latencyMs = null;
  }

  /**
   * Runs every second: closes connections that never authenticated or stopped answering pings,
   * refreshes expiring sessions, marks idle people AFK, and once a minute prunes expired data.
   */
  private sweep() {
    const { hub } = this;
    const now = Date.now();
    const probeNow = performance.now();
    for (const peer of hub.connections.sockets.values()) {
      if (peer.closed) continue;
      if (!peer.account && peer.deadline <= now) hub.disconnect(peer, 4401, "Authentication timeout");
      else if (peer.account) {
        if (peer.session!.expiresAt <= now) {
          const session = this.auth.getSession(peer.session!.id);
          if (!session) hub.disconnect(peer, 4401, "Session expired");
          else peer.session = session;
        }
        if (peer.closed) continue;
        if (peer.probe && probeNow - peer.probe.sentAt >= probeTimeoutMs) {
          hub.disconnect(peer);
          peer.socket.terminate();
        } else if (this.tick % probeIntervalSeconds === 0) {
          if (peer.probe) peer.latencyMs = null;
          else this.probe(peer);
        }
        if (this.tick % 5 === 0) this.checkIdle(peer, now);
      }
    }
    this.activities.sweep();
    this.talkPower.expire(now);
    this.tick++;
    const everyMinute = this.tick === 60;
    this.auth.sweep(now, everyMinute);
    hub.messageStorage.prune(now);
    pruneAudit(this.db, now - this.config.limits.audit_retention_hours * 3600000, this.config.limits.audit_events);
    if (everyMinute) {
      this.tick = 0;
      hub.directMessages.pruneLive(now);
      hub.liveText.prune(now);
      hub.liveAttachments.prune(now);
      this.moderation.prune(now);
    }
  }

  /** Marks a voice connection AFK once it has neither spoken nor acted for the server's AFK timeout. */
  private checkIdle(peer: Peer, now: number) {
    const timeout = this.hub.settings.afkTimeoutMinutes;
    if (!timeout || peer.afk || !peer.channelId) return;
    if (this.media.isSpeaking(peer.channelId, peer.id)) peer.lastActiveAt = now;
    else if (now - peer.lastActiveAt >= timeout * 60000) this.hub.markAfk(peer);
  }
}
