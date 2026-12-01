import { and, count, desc, eq, gt, gte, inArray, isNotNull, isNull, like, lt, notInArray, or, sql, sum } from "drizzle-orm";
import { alias } from "drizzle-orm/sqlite-core";
import { createHash, randomBytes, randomUUID } from "node:crypto";
import type { Config } from "../config";
import { audit, builtInRoleIds, channelPermissions, defaultPermissions, DEFAULT_ROLE_KEY, editableBuiltInRoleIds, INITIAL_ROLE, LOBBY,
  MAX_ACCOUNT_ROLES, inheritedChannelPermissions, limitAuditInserts, memberPermissions, permissions, pruneAudit, roleIds, roles, type Permission, type Role, type Store } from "../database";
import { accountRoleIds } from "./auth";
import { accounts, accountRoles, attachments, auditEvents, bans, channelOverrides, channels, hearingRestrictions, messageMentions, messageReactions, messages, rolePermissions, rolesTable, settings, speakingRestrictions,
  hostedAccounts, hostedAccountUsage, storedMessageUsage } from "../database/schema";
import { attachmentDataLength, bytesPerMiB, customReaction, directAttachmentOverhead, decode, defaultAfkTimeoutMinutes, defaultAttachmentMiB, maxAfkTimeoutMinutes, maxSupportedAttachmentMiB, pokeMaxLength, type httpBodies, type Request, version } from "../protocol";
import { errorResponse, fail, ProtocolError, RateLimit } from "../security/errors";
import { sanitizeChatHtml } from "../security/html";
import { PasswordWork } from "../security/work";
import { Auth, banExpiry, isBanned, type Account, type Session } from "./auth";
import { CustomEmojis } from "./custom-emojis";
import { DirectMessages, type EncryptedFile } from "./direct-messages";
import { LiveMessageIndex, liveMessageLifetime } from "./live-message-index";
import { Media, type VideoSource, type WhisperRoute } from "./media";
import { MessageSearch } from "./message-search";
import { attachmentUsage, MessageStorage } from "./message-storage";

type Channel = typeof channels.$inferSelect;
type Socket = { sendText(data: string): number; ping(data: Buffer): number; close(code?: number, reason?: string): unknown; terminate(): unknown };
type Peer = { id: string; socket: Socket; source: string; session: Session | null; account: Account | null; channelId: string | null; membershipEpoch: number;
  /** A channel whose chat this connection follows without joining it. */
  viewChannelId: string | null;
  connectedAt: number; latencyMs: number | null; probe?: { token: Buffer; sentAt: number };
  afk: boolean; afkMessage: string;
  /** `Date.now()` when the person last spoke or acted, for the server's AFK timer. */
  lastActiveAt: number;
  muted: boolean; deafened: boolean; adminMuted: boolean; adminDeafened: boolean;
  /**
   * A channel a moderator moved this connection into without its own `join` or `speak` grant.
   * The placement stands in for both grants there, behind a server mute that lasts until a
   * moderator lifts it or the connection leaves.
   */
  placedChannelId: string | null; placementMuted: boolean;
  deadline: number; closed: boolean; pending: number;
  queue: Promise<void>; latest: number; replayBytes: number; replies: Map<number, { digest: string; reply: string; size: number }> };
type AttachmentData = { name: string; size: number; data: Buffer };
type MessageReference = Pick<typeof messages.$inferSelect, "id" | "channelId" | "senderId" | "recipientId"> & {
  /** What a reply to this live message shows when channel history is not stored. */
  preview?: ReplyPreview;
  stickerId?: string;
};
type ReplyPreview = { id: string; senderId: string; senderName: string; text: string; attachmentName?: string; stickerId?: string };
type ReplyReference = ReplyPreview | { id: string; missing: true };
type Mentions = { accounts: string[]; roles: Role[] };
type Reaction = { emoji: string; count: number; me: boolean };
type AttachmentInfo = { name: string; size: number };
type StoredMessageRow = { message: typeof messages.$inferSelect; senderName: string };
const replyPreviewLength = 120;
/** Requests that only a person acting sends, so they restart the AFK timer. Background sync and media setup do not. */
const activeRequests = new Set<Request["type"]>(["presence.set", "channel.join", "channel.leave", "channel.view", "chat.typing",
  "message.send", "message.edit", "message.delete", "message.react", "message.pin", "message.search",
  "direct.send", "direct.edit", "direct.delete", "direct.poke"]);
/** Catalog items per `emoji.list` page, and the largest catalog sent inside a snapshot. */
const customEmojiPage = 500;
const maxReactionEmoji = 20;
const emojiCharacters = /^[\p{Extended_Pictographic}\p{Regional_Indicator}\p{Emoji_Component}\u200D\uFE0F\u20E3]+$/u;
const emojiBase = /[\p{Extended_Pictographic}\p{Regional_Indicator}\u20E3]/u;
const graphemes = new Intl.Segmenter(undefined, { granularity: "grapheme" });
/** Accepts exactly one emoji grapheme, including ZWJ sequences, flags, keycaps and skin tones. */
function isEmoji(value: string) {
  if (!emojiCharacters.test(value) || !emojiBase.test(value)) return false;
  const iterator = graphemes.segment(value)[Symbol.iterator]();
  return !iterator.next().done && iterator.next().done === true;
}
/** A live message's files, in order, with their total size. */
type LiveAttachment = { message: MessageReference; files: AttachmentData[]; size: number; expiresAt: number };
type ChannelChange = Extract<Request, { type: "channel.edit" | "channel.create" }>["payload"];
export type AccountFilter = { after?: string; search?: string; role?: string; status?: "banned" | "active" };
const compareChannels = (a: Channel, b: Channel) =>
  a.position - b.position || a.name.localeCompare(b.name) || a.id.localeCompare(b.id);
const replyWindow = 16;
const probeIntervalSeconds = 10;
const probeTimeoutMs = 20_000;
const replayByteLimit = 262144;
const liveAttachmentLimit = 32 * bytesPerMiB;
const liveAttachmentLimitPerAccount = 8 * bytesPerMiB;
const registrationGrants = new Set<Permission>(memberPermissions);
const configurableRoles = new Set<Role>(editableBuiltInRoleIds);
const videoPermissions = { screen: "shareScreen", camera: "useCamera" } satisfies Record<VideoSource, Permission>;
const auditActor = alias(accounts, "audit_actor_account");
const auditTarget = alias(accounts, "audit_target_account");
const kickSeconds = 60;

export class Realtime {
  private readonly peers = new Map<string, Peer>();
  private readonly connected = new Map<string, Peer>();
  private readonly online = new Map<string, Set<Peer>>();
  private readonly memberships = new Map<string, Set<Peer>>();
  private readonly viewers = new Map<string, Set<Peer>>();
  private readonly catalog = new Map<string, Channel>();
  private readonly roleGrants = new Map<Role, Set<Permission>>();
  private readonly customRoles = new Map<Role, number>();
  /** Every role's current name, keyed by role ID. */
  private readonly roleNames = new Map<Role, string>();
  /** Roles members may @mention; mentions of other roles are rejected. */
  private readonly mentionableRoles = new Set<Role>();
  /** Roles clients leave out of member badges. */
  private readonly badgeHiddenRoles = new Set<Role>();
  private readonly overrides = new Map<string, Map<string, boolean>>();
  /** Memoised permission results keyed by role set, channel and permission. Cleared whenever grants, overrides or the channel tree change. */
  private readonly permissionCache = new Map<string, boolean>();
  /** Increases whenever any account's roles change, so role managers can refresh their account listings. */
  private accountsRevision = 0;
  private readonly liveText = new LiveMessageIndex<MessageReference>();
  private readonly liveAttachments = new Map<string, LiveAttachment>();
  private readonly liveAttachmentBytesByAccount = new Map<string, number>();
  private liveAttachmentBytes = 0;
  private readonly attachmentDownloadRate: RateLimit;
  private readonly requestRate: RateLimit;
  private readonly messageRate: RateLimit;
  private readonly pokeRate = new RateLimit(6);
  private readonly typingRate = new RateLimit(40);
  private readonly directMessages: DirectMessages;
  private readonly messageSearch: MessageSearch;
  private readonly messageStorage: MessageStorage;
  private readonly customEmojis: CustomEmojis;
  private readonly mediaRate: RateLimit;
  private readonly iceRate: RateLimit;
  private readonly joinRate: RateLimit;
  private readonly timer: ReturnType<typeof setInterval>;
  private tick = 0;
  private pending = 0;
  private readonly pendingByIp = new Map<string, number>();
  private readonly pendingLimitPerIp: number;
  private readonly passwordWork = new PasswordWork();
  private readonly kicked = new Map<string, number>();
  private motd: string;
  private motdHtml: string;
  private defaultRole: Role;
  private defaultAudioBitrate: number | null;
  private maxAttachmentMiB: number;
  private afkTimeoutMinutes: number;
  private banner: string | null;

  constructor(private readonly db: Store, private readonly auth: Auth, private readonly media: Media, private readonly config: Config) {
    this.messageStorage = new MessageStorage(db, config.messaging);
    this.customEmojis = new CustomEmojis(db, config.limits);
    this.messageSearch = new MessageSearch(config);
    this.directMessages = new DirectMessages(db, config, this.messageStorage);
    this.banner = db.select().from(settings).where(eq(settings.key, "bannerImageUrl")).get()?.value ?? null;
    this.motd = db.select().from(settings).where(eq(settings.key, "motd")).get()?.value ?? "";
    this.motdHtml = db.select().from(settings).where(eq(settings.key, "motdHtml")).get()?.value ?? "";
    this.defaultRole = db.select().from(settings).where(eq(settings.key, DEFAULT_ROLE_KEY)).get()?.value ?? INITIAL_ROLE;
    const bitrate = db.select().from(settings).where(eq(settings.key, "defaultAudioBitrate")).get()?.value;
    this.defaultAudioBitrate = bitrate === undefined ? null : Number(bitrate);
    const attachmentLimit = Number(db.select().from(settings).where(eq(settings.key, "maxAttachmentMiB")).get()?.value);
    this.maxAttachmentMiB = Number.isInteger(attachmentLimit) && attachmentLimit >= 1 && attachmentLimit <= maxSupportedAttachmentMiB
      ? attachmentLimit : defaultAttachmentMiB;
    const afkTimeout = Number(db.select().from(settings).where(eq(settings.key, "afkTimeoutMinutes")).get()?.value ?? defaultAfkTimeoutMinutes);
    this.afkTimeoutMinutes = Number.isInteger(afkTimeout) && afkTimeout >= 0 && afkTimeout <= maxAfkTimeoutMinutes
      ? afkTimeout : defaultAfkTimeoutMinutes;
    db.delete(channels).where(eq(channels.temporary, true)).run();
    for (const channel of db.select().from(channels).all()) this.catalog.set(channel.id, channel);
    for (const { id, name, rank, mentionable, badgeHidden } of db.select().from(rolesTable).orderBy(desc(rolesTable.rank)).all()) {
      this.roleNames.set(id, name);
      if (rank < 0) this.customRoles.set(id, rank);
      if (mentionable) this.mentionableRoles.add(id);
      if (badgeHidden) this.badgeHiddenRoles.add(id);
    }
    for (const { role, permission } of db.select().from(rolePermissions).all()) {
      const grants = this.roleGrants.get(role) ?? new Set<Permission>();
      grants.add(permission as Permission);
      this.roleGrants.set(role, grants);
    }
    for (const { channelId, role, permission, allow } of db.select().from(channelOverrides).all()) {
      const overrides = this.overrides.get(channelId) ?? new Map();
      overrides.set(`${role}/${permission}`, allow);
      this.overrides.set(channelId, overrides);
    }
    this.requestRate = new RateLimit(config.limits.websocket_requests_per_minute);
    this.mediaRate = new RateLimit(config.limits.media_per_minute);
    this.iceRate = new RateLimit(config.limits.ice_restarts_per_minute);
    this.joinRate = new RateLimit(config.limits.channel_joins_per_minute);
    this.attachmentDownloadRate = new RateLimit(config.limits.attachment_download_bytes_per_minute);
    this.messageRate = new RateLimit(config.messaging.per_minute);
    this.pendingLimitPerIp = Math.min(config.limits.pending_connections_per_ip, Math.max(1, Math.floor(config.limits.pending_connections / 2)));
    limitAuditInserts(db, config.limits.audit_events);
    this.timer = setInterval(() => this.sweep(), 1000);
    auth.onRevoked = (ids) => {
      for (const peer of this.peers.values()) if (peer.session && ids.has(peer.session.id)) this.disconnect(peer, 4401, "Session revoked");
    };
    auth.onAccountChanged = (id) => this.accountChanged(id);
    auth.onAccountCreated = () => this.broadcastAll("state.invalidated", {});
    media.event = (channelId, type, payload) => {
      if (type === "channel.voiceActivity") {
        const { connectionId, speaking } = payload as { connectionId: string; speaking: boolean };
        const speaker = this.connected.get(connectionId);
        if (speaking && speaker) speaker.lastActiveAt = Date.now();
        this.broadcastVisible(channelId, type, payload);
      }
      else this.broadcast(this.memberships.get(channelId), type, payload);
    };
    media.peerEvent = (peerId, type, payload) => {
      const peer = this.connected.get(peerId);
      if (peer) this.event(peer, type, payload);
    };
  }

  open(id: string, socket: Socket, source: string) {
    const pendingFromSource = this.pendingByIp.get(source) ?? 0;
    if (this.pending >= this.config.limits.pending_connections || pendingFromSource >= this.pendingLimitPerIp) {
      socket.close(4429, "Too many pending connections");
      return;
    }
    this.pending++;
    this.pendingByIp.set(source, pendingFromSource + 1);
    this.peers.set(id, { id: randomUUID(), socket, source, session: null, account: null, channelId: null, membershipEpoch: 0, viewChannelId: null,
      connectedAt: 0, latencyMs: null,
      afk: false, afkMessage: "", lastActiveAt: Date.now(),
      muted: false, deafened: false, adminMuted: false, adminDeafened: false, placedChannelId: null, placementMuted: false, deadline: Date.now() + 5000, closed: false,
      pending: 0, queue: Promise.resolve(), latest: 0, replayBytes: 0, replies: new Map() });
  }
  receive(id: string, message: unknown) {
    const peer = this.peers.get(id);
    if (!peer || peer.closed) return;
    peer.pending++;
    if (peer.pending > this.config.limits.websocket_pending) { this.disconnect(peer, 4429, "Too many pending requests"); return; }
    peer.queue = peer.queue.then(async () => {
      try { if (!peer.closed) await this.respond(peer, message); }
      finally { peer.pending--; }
    }).catch(() => this.disconnect(peer, 1011, "Internal server error"));
  }
  closed(id: string) {
    const peer = this.peers.get(id);
    if (peer) this.disconnect(peer);
    this.peers.delete(id);
  }
  receivedPong(id: string, data: Buffer) {
    const peer = this.peers.get(id);
    if (!peer?.probe || peer.closed || !peer.probe.token.equals(data)) return;
    peer.latencyMs = Math.round(performance.now() - peer.probe.sentAt);
    peer.probe = undefined;
  }
  private probeConnection(peer: Peer) {
    const token = randomBytes(8);
    peer.probe = { token, sentAt: performance.now() };
    if (peer.socket.ping(token) === 0) peer.latencyMs = null;
  }
  private releasePending(source: string) {
    this.pending--;
    const remaining = this.pendingByIp.get(source)! - 1;
    if (remaining) this.pendingByIp.set(source, remaining);
    else this.pendingByIp.delete(source);
  }
  private disconnect(peer: Peer, code?: number, reason?: string) {
    if (peer.closed) return;
    peer.closed = true;
    if (peer.account) {
      this.connected.delete(peer.id);
      const group = this.online.get(peer.account.id)!;
      group.delete(peer);
      if (!group.size) this.online.delete(peer.account.id);
      this.leave(peer);
      this.unview(peer);
      audit(this.db, peer.account.id, "connection.closed", null, { connectionId: peer.id });
      if (!group.size) {
        this.broadcastAll("presence.offline", { accountId: peer.account.id });
      } else this.presenceAccount(peer.account.id);
    } else this.releasePending(peer.source);
    if (code) peer.socket.close(code, reason);
  }
  private sweep() {
    const now = Date.now();
    const probeNow = performance.now();
    for (const peer of this.peers.values()) {
      if (peer.closed) continue;
      if (!peer.account && peer.deadline <= now) this.disconnect(peer, 4401, "Authentication timeout");
      else if (peer.account) {
        if (peer.session!.expiresAt <= now) {
          const session = this.auth.getSession(peer.session!.id);
          if (!session) this.disconnect(peer, 4401, "Session expired");
          else peer.session = session;
        }
        if (peer.closed) continue;
        if (peer.probe && probeNow - peer.probe.sentAt >= probeTimeoutMs) {
          this.disconnect(peer);
          peer.socket.terminate();
        } else if (this.tick % probeIntervalSeconds === 0) {
          if (peer.probe) peer.latencyMs = null;
          else this.probeConnection(peer);
        }
        if (this.tick % 5 === 0) this.checkIdle(peer, now);
      }
    }
    this.tick++;
    const persistent = this.tick === 60;
    this.auth.sweep(now, persistent);
    this.messageStorage.prune(now);
    pruneAudit(this.db, now - this.config.limits.audit_retention_hours * 3600000, this.config.limits.audit_events);
    if (persistent) {
      this.tick = 0;
      this.directMessages.pruneLive(now);
      this.liveText.prune(now);
      for (const [id, entry] of this.liveAttachments) {
        if (entry.expiresAt <= now) this.removeLiveAttachment(id);
      }
      for (const [accountId, until] of this.kicked) if (until <= now) this.kicked.delete(accountId);
    }
  }
  /** Marks a voice connection AFK once it has neither spoken nor acted for the server's AFK timeout. */
  private checkIdle(peer: Peer, now: number) {
    if (!this.afkTimeoutMinutes || peer.afk || !peer.channelId) return;
    if (this.media.isSpeaking(peer.channelId, peer.id)) peer.lastActiveAt = now;
    else if (now - peer.lastActiveAt >= this.afkTimeoutMinutes * 60000) this.markAfk(peer);
  }
  /** Sets AFK on someone else's behalf. They clear it themselves with `presence.set`. */
  private markAfk(peer: Peer) {
    peer.afk = true;
    peer.afkMessage = "";
    this.applyPresence(peer);
  }
  /** Stops the media a connection's mute, deafen and AFK state no longer allows, and tells the channel. */
  private applyPresence(peer: Peer) {
    const member = this.member(peer);
    if (member.deafened) this.media.stopSending(peer.id);
    else if (member.muted) this.media.stopSending(peer.id, "audio");
    if (member.deafened) this.media.stopReceiving(peer.id);
    this.memberChanged(peer);
    return member;
  }
  async close() {
    clearInterval(this.timer);
    this.messageSearch.close();
    for (const peer of this.peers.values()) {
      this.disconnect(peer, 1001, "Server shutdown");
      peer.socket.terminate();
    }
    await Promise.all([...this.peers.values()].map(({ queue }) => queue));
    this.peers.clear();
  }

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
      if (cached?.digest === digest) { this.send(peer, cached.reply); return; }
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
    this.send(peer, serialized);
    if (!peer.account) this.disconnect(peer, 4401, "Authentication required");
  }
  private send(peer: Peer, text: string) {
    if (!peer.closed && peer.socket.sendText(text) === 0) {
      this.disconnect(peer);
      peer.socket.terminate();
    }
  }
  private event(peer: Peer, type: string, payload: unknown) {
    this.send(peer, JSON.stringify({ version: 1, type, payload }));
  }
  private broadcast(peers: Iterable<Peer> | undefined, type: string, payload: unknown, except?: Peer) {
    if (!peers) return;
    const text = JSON.stringify({ version: 1, type, payload });
    for (const peer of [...peers]) if (peer !== except) this.send(peer, text);
  }
  private activeDevices(accountId: string) {
    return [...(this.online.get(accountId) ?? [])].filter(({ session }) => session && this.auth.getSession(session.id));
  }
  private broadcastVisible(channelId: string, type: string, payload: unknown) {
    const channel = this.catalog.get(channelId);
    if (!channel) return;
    for (const peers of this.online.values()) {
      if ([...peers].some((peer) => this.canJoin(peer, channel))) this.broadcast(peers, type, payload);
    }
  }
  private treeMember(peer: Peer, channelId: string) {
    return { ...this.member(peer), speaking: this.media.isSpeaking(channelId, peer.id) };
  }
  private memberChanged(peer: Peer) {
    if (!peer.channelId) return;
    const channelId = peer.channelId;
    this.broadcast(this.memberships.get(channelId), "channel.userChanged", { channelId, ...this.member(peer) });
    this.broadcastVisible(channelId, "channel.member", { channelId, ...this.treeMember(peer, channelId) });
  }
  private broadcastAll(type: string, payload: unknown) {
    this.broadcast([...this.online.values()].flatMap((set) => [...set]), type, payload);
  }
  private presenceAccount(accountId: string, except?: Peer) {
    const members = this.online.get(accountId);
    if (!members?.size) return;
    const { id, displayName, avatarId } = members.values().next().value!.account!;
    this.broadcast([...this.online.values()].flatMap((set) => [...set]), "presence.changed",
      { accountId: id, displayName, avatarId, connections: members.size }, except);
  }
  private accountChanged(id: string) {
    const peers = this.online.get(id);
    if (!peers?.size) return;
    const account = this.auth.account(id);
    for (const peer of [...peers]) {
      peer.account = account;
      this.recheck(peer);
      this.memberChanged(peer);
    }
    this.presenceAccount(id);
    this.broadcast(peers, "state.invalidated", {});
  }
  private verify(peer: Peer) {
    if (peer.closed || !peer.session || !peer.account) fail("AUTH_FAILED");
    const session = this.auth.getSession(peer.session.id);
    if (!session || isBanned(this.db, session.accountId)) {
      this.disconnect(peer, 4401, "Session unavailable");
      fail("AUTH_FAILED");
    }
    peer.session = session;
    this.auth.touch(session);
    return peer.account;
  }
  private placed(peer: Peer, channel: Channel) {
    return peer.channelId === channel.id && peer.placedChannelId === channel.id;
  }
  private canJoin(peer: Peer, channel: Channel) {
    return this.placed(peer, channel) || this.allowed(peer.account!, "join", channel);
  }
  private canSpeak(peer: Peer, channel: Channel) {
    return this.placed(peer, channel) || this.allowed(peer.account!, "speak", channel);
  }
  private allowed(account: { roles: readonly Role[] }, permission: Permission, channel?: Channel, reparented?: Channel) {
    return this.rolesAllowed(account.roles, permission, channel, reparented);
  }
  private roleAllowed(role: Role, permission: Permission, channel?: Channel) {
    return this.rolesAllowed([role], permission, channel);
  }
  /**
   * Combines every held role. Owner always passes. Otherwise the nearest channel level with an override for any
   * held role decides, and an allow there beats a deny. Without one, any held role's server-wide grant allows.
   */
  private rolesAllowed(held: readonly Role[], permission: Permission, channel?: Channel, reparented?: Channel) {
    if (held.includes(roleIds.Owner)) return true;
    // A proposed move affects both the moved channel and its descendants.
    const cacheable = !reparented && (!channel || this.catalog.get(channel.id) === channel);
    const key = `${held.join("\0")}\0${channel?.id ?? ""}\0${permission}`;
    const cached = cacheable ? this.permissionCache.get(key) : undefined;
    if (cached !== undefined) return cached;
    const result = this.channelOverride(held, permission, channel, reparented) ?? held.some((role) => this.roleGrants.get(role)?.has(permission));
    if (cacheable) {
      if (this.permissionCache.size >= 100_000) this.permissionCache.clear();
      this.permissionCache.set(key, result);
    }
    return result;
  }
  private channelParent(channel: Channel, reparented?: Channel) {
    const parentId = channel.id === reparented?.id ? reparented.parentId : channel.parentId;
    return parentId ? this.catalog.get(parentId) : undefined;
  }
  private channelOverride(held: readonly Role[], permission: Permission, channel?: Channel, reparented?: Channel) {
    for (let current = channel; current; current = this.channelParent(current, reparented)) {
      const overrides = this.overrides.get(current.id);
      if (!overrides) continue;
      let denied = false;
      for (const role of held) {
        const override = overrides.get(`${role}/${permission}`);
        if (override) return true;
        if (override === false) denied = true;
      }
      if (denied) return false;
    }
    return undefined;
  }
  private clearPermissionCache() { this.permissionCache.clear(); }
  private require(account: Account, permission: Permission, channel?: Channel, reparented?: Channel) {
    if (!this.allowed(account, permission, channel, reparented)) fail("FORBIDDEN");
  }
  authorize(accountId: string, permission: Permission) {
    const account = this.auth.account(accountId);
    this.require(account, permission);
    return account;
  }
  private rank(role: Role) {
    // Custom roles share a tier between Moderator and Administrator.
    if (this.customRoles.has(role)) return 2.5;
    const rank = builtInRoleIds.indexOf(role);
    return rank < 0 ? fail("NOT_FOUND") : rank;
  }
  /** An account's place in the hierarchy is that of its highest-ranked role; one without roles ranks below every role. */
  private effectiveRank(account: { roles: readonly Role[] }) {
    return Math.max(-1, ...account.roles.map((role) => this.rank(role)));
  }
  private holdsServerGrants(actor: Account, grants?: ReadonlySet<Permission>) {
    return [...grants ?? []].every((permission) => this.allowed(actor, permission));
  }
  private holdsRoleGrants(actor: Account, role: Role, grants = this.roleGrants.get(role)) {
    if (actor.roles.includes(roleIds.Owner)) return true;
    if (!this.holdsServerGrants(actor, grants)) return false;
    // Effective grants can only differ from their parent where the role or one the actor holds has an override.
    for (const [channelId, overrides] of this.overrides) {
      for (const permission of inheritedChannelPermissions) {
        if (!overrides.has(`${role}/${permission}`) && !actor.roles.some((held) => overrides.has(`${held}/${permission}`))) continue;
        const channel = this.channel(channelId);
        const granted = this.channelOverride([role], permission, channel) ?? grants?.has(permission);
        if (granted && !this.allowed(actor, permission, channel)) return false;
      }
    }
    return true;
  }
  private canManageRole(actor: Account, role: Role) {
    return this.rank(role) < this.effectiveRank(actor) && this.holdsRoleGrants(actor, role);
  }
  private rolesByRank() {
    return [...builtInRoleIds].reverse().flatMap((id, index) => index === 2 ? [...this.customRoles.keys(), id] : [id]);
  }
  private lowerRoles(actor: Account) {
    const rank = this.effectiveRank(actor);
    return [...builtInRoleIds, ...this.customRoles.keys()].filter((role) => this.rank(role) < rank);
  }
  listAccounts(accountId: string, filter: AccountFilter = {}) {
    const actor = this.authorize(accountId, "manageRoles");
    const { after, role, status } = filter;
    const search = filter.search?.trim();
    const escaped = search?.replace(/[\\%_]/g, (character) => `\\${character}`);
    const activeBans = this.db.select({ accountId: bans.accountId }).from(bans)
      .where(or(isNull(bans.expiresAt), gt(bans.expiresAt, Date.now())));
    const rows = this.db.select({ id: accounts.id, displayName: accounts.displayName, badge: accounts.badge })
      .from(accounts).where(and(
        after ? gt(accounts.id, after) : undefined,
        // Names match anywhere; IDs only by prefix, since every hex character appears in most IDs.
        escaped ? or(sql`${accounts.displayName} LIKE ${`%${escaped}%`} ESCAPE '\\'`,
          sql`${accounts.id} LIKE ${`${escaped}%`} ESCAPE '\\'`) : undefined,
        role ? inArray(accounts.id, this.db.select({ accountId: accountRoles.accountId }).from(accountRoles).where(eq(accountRoles.role, role))) : undefined,
        status === "banned" ? inArray(accounts.id, activeBans) : status === "active" ? notInArray(accounts.id, activeBans) : undefined,
      )).orderBy(accounts.id).limit(51).all();
    const page = rows.slice(0, 50);
    const held = accountRoleIds(this.db, page.map(({ id }) => id));
    const manageable = new Set(this.lowerRoles(actor).filter((role) => this.holdsRoleGrants(actor, role)));
    const actorCanBan = this.allowed(actor, "ban");
    const actorRank = this.effectiveRank(actor);
    const accountsPage = page.map((row) => {
      const roles = held.get(row.id)!;
      const account = { ...row, role: roles[0], roles };
      const bannedUntil = banExpiry(this.db, account.id);
      return {
        ...account,
        editable: this.effectiveRank(account) < actorRank,
        bannable: actorCanBan && this.canBan(actor, account),
        banned: bannedUntil !== undefined,
        bannedUntil: bannedUntil ?? null,
      };
    });
    const canDefineRoles = actorRank >= this.rank(roleIds.Administrator);
    const customRoles = [...this.customRoles.keys()];
    return { accounts: accountsPage, next: rows.length > 50 ? accountsPage.at(-1)!.id : null,
      roles: [...manageable], allRoles: [...builtInRoleIds, ...customRoles],
      builtInRoles: canDefineRoles ? roles.map((builtIn) => {
        const id = roleIds[builtIn];
        return { ...this.roleDefinition(id), editable: configurableRoles.has(id) && manageable.has(id),
          renamable: this.canRenameRole(actor, id), defaultPermissions: [...defaultPermissions[builtIn]] };
      }) : [],
      customRoles: canDefineRoles ? customRoles.map((id) => ({ ...this.roleDefinition(id), renamable: this.canRenameRole(actor, id) })) : [],
      assignablePermissions: canDefineRoles ? permissions.filter((permission) => this.allowed(actor, permission)) : [],
      canDefineRoles, defaultRole: this.defaultRole, registrationPermissions: [...registrationGrants] };
  }
  /**
   * Combining roles can unlock a permission that no single role grants on its own, for example when removing a role
   * lifts its channel deny. Wherever the change unlocks a permission, the actor must hold it there too.
   */
  private authorizeRoleSetChange(actor: Account, before: readonly Role[], after: readonly Role[]) {
    for (const permission of permissions) {
      if (!this.rolesAllowed(before, permission) && this.rolesAllowed(after, permission)) this.require(actor, permission);
    }
    for (const channel of this.catalog.values()) {
      for (const permission of inheritedChannelPermissions) {
        if (!this.rolesAllowed(before, permission, channel) && this.rolesAllowed(after, permission, channel)) {
          this.require(actor, permission, channel);
        }
      }
    }
  }
  addRole(actor: Account, accountId: string, role: Role) { return this.changeRole(actor, accountId, role, true); }
  removeRole(actor: Account, accountId: string, role: Role) { return this.changeRole(actor, accountId, role, false); }
  /** Requires outranking every role the account holds and controlling the changed role's grants. */
  private changeRole(actor: Account, accountId: string, role: Role, add: boolean) {
    this.require(actor, "manageRoles");
    const target = this.auth.account(accountId);
    if (!this.roleNames.has(role)) fail("NOT_FOUND");
    if (this.effectiveRank(target) >= this.effectiveRank(actor) || !this.canManageRole(actor, role)) fail("FORBIDDEN");
    if (target.roles.includes(role) === add) return { roles: target.roles };
    if (add && target.roles.length >= MAX_ACCOUNT_ROLES) {
      throw new ProtocolError("CONFLICT", `An account can hold at most ${MAX_ACCOUNT_ROLES} roles.`);
    }
    this.authorizeRoleSetChange(actor, target.roles, add ? [...target.roles, role] : target.roles.filter((held) => held !== role));
    const roles = this.db.transaction((tx) => {
      if (add) tx.insert(accountRoles).values({ accountId, role }).run();
      else tx.delete(accountRoles).where(and(eq(accountRoles.accountId, accountId), eq(accountRoles.role, role))).run();
      const roles = accountRoleIds(tx, [accountId]).get(accountId)!;
      audit(tx, actor.id, add ? "role.added" : "role.removed", accountId, { role, roleName: this.roleNames.get(role) ?? null, roles });
      return roles;
    }, { behavior: "immediate" });
    this.accountChanged(accountId);
    this.accountsRevision++;
    const managers = [...this.online.values()].flatMap((peers) => [...peers])
      .filter((peer) => peer.account!.id !== accountId && this.allowed(peer.account!, "manageRoles"));
    this.broadcast(managers, "state.invalidated", {});
    return { roles };
  }
  setBadge(actorId: string, accountId: string, label: string | null) {
    const actor = this.authorize(actorId, "manageRoles");
    const target = this.auth.account(accountId);
    this.subordinate(actor, target);
    const badge = label?.trim() ?? null;
    if (target.badge !== badge) {
      this.db.transaction((tx) => {
        tx.update(accounts).set({ badge }).where(eq(accounts.id, accountId)).run();
        audit(tx, actor.id, "account.badge_changed", accountId, { previousBadge: target.badge, badge });
      }, { behavior: "immediate" });
      this.accountChanged(accountId);
    }
    return { badge };
  }
  private roleDefinition(id: Role) {
    return { id, name: this.roleNames.get(id)!, permissions: [...this.roleGrants.get(id) ?? []], mentionable: this.mentionableRoles.has(id),
      badgeHidden: this.badgeHiddenRoles.has(id) };
  }
  /**
   * Owners may rename every role, Owner included: a name is only a label. Others need to manage the role.
   * The same rule covers hiding a role's badge, which is also only presentation.
   */
  private canRenameRole(actor: Account, id: Role) {
    if (actor.roles.includes(roleIds.Owner)) return true;
    return this.effectiveRank(actor) >= this.rank(roleIds.Administrator) && this.canManageRole(actor, id);
  }
  private requireUniqueRoleName(name: string, except?: Role) {
    const folded = name.toLowerCase();
    if ([...this.roleNames].some(([id, other]) => id !== except && other.toLowerCase() === folded)) {
      throw new ProtocolError("CONFLICT", "A role with that name already exists.");
    }
  }
  /** Checks that `actor` may give `id` exactly `grants`. */
  private authorizeRoleGrants(actor: Account, id: Role, grants: Set<Permission>) {
    if (!this.holdsRoleGrants(actor, id, grants)) fail("FORBIDDEN");
    if (id === this.defaultRole && [...grants].some((permission) => !registrationGrants.has(permission))) {
      throw new ProtocolError("CONFLICT", "Choose a different default role before granting elevated permissions to this role.");
    }
  }
  /** New roles are not mentionable and show their badge unless asked. */
  createRole(accountId: string, name: string, grants: Permission[], mentionable = false, badgeHidden = false) {
    const actor = this.authorize(accountId, "manageRoles");
    if (this.effectiveRank(actor) < this.rank(roleIds.Administrator)) fail("FORBIDDEN");
    this.requireUniqueRoleName(name);
    const id = randomUUID();
    const unique = new Set(grants);
    this.authorizeRoleGrants(actor, id, unique);
    // Negative database ranks distinguish custom roles from the fixed built-in ranks.
    const rank = Math.min(0, ...this.customRoles.values()) - 1;
    this.db.transaction((tx) => {
      tx.insert(rolesTable).values({ id, name, rank, mentionable, badgeHidden }).run();
      if (unique.size) tx.insert(rolePermissions).values([...unique].map((permission) => ({ role: id, permission }))).run();
      audit(tx, actor.id, "role.created", id, { name, previousPermissions: [], permissions: [...unique], previousMentionable: false, mentionable,
        ...badgeHidden ? { badgeHidden } : {} });
    }, { behavior: "immediate" });
    this.roleNames.set(id, name);
    this.customRoles.set(id, rank);
    if (mentionable) this.mentionableRoles.add(id);
    if (badgeHidden) this.badgeHiddenRoles.add(id);
    this.roleGrants.set(id, unique);
    this.clearPermissionCache();
    this.recheckAll();
    return this.roleDefinition(id);
  }
  /**
   * Omitted fields keep their current value. Renaming and hiding the badge need `canRenameRole`;
   * grant changes need the role to be editable.
   */
  editRole(accountId: string, id: Role,
    changes: { name?: string; permissions?: Permission[]; mentionable?: boolean; badgeHidden?: boolean }) {
    const actor = this.authorize(accountId, "manageRoles");
    if (this.effectiveRank(actor) < this.rank(roleIds.Administrator)) fail("FORBIDDEN");
    const previousName = this.roleNames.get(id);
    if (previousName === undefined) fail("NOT_FOUND");
    const name = changes.name?.trim() ?? previousName;
    const renaming = name !== previousName;
    if (renaming) {
      if (!this.canRenameRole(actor, id)) fail("FORBIDDEN");
      this.requireUniqueRoleName(name, id);
    }
    const previousBadgeHidden = this.badgeHiddenRoles.has(id);
    const badgeHidden = changes.badgeHidden ?? previousBadgeHidden;
    const redisplaying = badgeHidden !== previousBadgeHidden;
    if (redisplaying && !this.canRenameRole(actor, id)) fail("FORBIDDEN");
    const previousPermissions = [...this.roleGrants.get(id) ?? []];
    const previousMentionable = this.mentionableRoles.has(id);
    const unique = new Set(changes.permissions ?? previousPermissions);
    const nextMentionable = changes.mentionable ?? previousMentionable;
    const sameGrants = previousPermissions.length === unique.size && previousPermissions.every((permission) => unique.has(permission));
    // Supplying grants is checked even when they match, as it always was.
    if (changes.permissions !== undefined || changes.mentionable !== undefined) {
      if (!this.customRoles.has(id) && !configurableRoles.has(id)) fail("FORBIDDEN");
      if (!this.canManageRole(actor, id)) fail("FORBIDDEN");
      this.authorizeRoleGrants(actor, id, unique);
    }
    const regranting = !sameGrants || nextMentionable !== previousMentionable;
    if (!renaming && !redisplaying && !regranting) return this.roleDefinition(id);
    this.db.transaction((tx) => {
      if (renaming) {
        tx.update(rolesTable).set({ name }).where(eq(rolesTable.id, id)).run();
        audit(tx, actor.id, "role.renamed", id, { previousName, name });
      }
      if (redisplaying) {
        tx.update(rolesTable).set({ badgeHidden }).where(eq(rolesTable.id, id)).run();
        audit(tx, actor.id, "role.display_changed", id, { name, previousBadgeHidden, badgeHidden });
      }
      if (regranting) {
        tx.delete(rolePermissions).where(eq(rolePermissions.role, id)).run();
        tx.update(rolesTable).set({ mentionable: nextMentionable }).where(eq(rolesTable.id, id)).run();
        if (unique.size) tx.insert(rolePermissions).values([...unique].map((permission) => ({ role: id, permission }))).run();
        audit(tx, actor.id, "role.permissions_changed", id, {
          name, previousPermissions, permissions: [...unique],
          ...nextMentionable !== previousMentionable ? { previousMentionable, mentionable: nextMentionable } : {},
        });
      }
    }, { behavior: "immediate" });
    this.roleNames.set(id, name);
    if (badgeHidden) this.badgeHiddenRoles.add(id);
    else this.badgeHiddenRoles.delete(id);
    if (regranting) {
      if (nextMentionable) this.mentionableRoles.add(id);
      else this.mentionableRoles.delete(id);
      this.roleGrants.set(id, unique);
      this.clearPermissionCache();
      this.recheckAll();
    } else this.broadcastAll("state.invalidated", {});
    return this.roleDefinition(id);
  }
  deleteRole(accountId: string, id: Role) {
    const actor = this.authorize(accountId, "manageRoles");
    if (this.effectiveRank(actor) < this.rank(roleIds.Administrator)) fail("FORBIDDEN");
    if (!this.customRoles.has(id)) fail("NOT_FOUND");
    if (!this.canManageRole(actor, id)) fail("FORBIDDEN");
    if (this.defaultRole === id) throw new ProtocolError("CONFLICT", "Choose a different default role before deleting this role.");
    const name = this.roleNames.get(id);
    this.db.transaction((tx) => {
      if (tx.select().from(accountRoles).where(eq(accountRoles.role, id)).limit(1).get()) {
        throw new ProtocolError("CONFLICT", "Reassign accounts using this role before deleting it.");
      }
      tx.delete(channelOverrides).where(eq(channelOverrides.role, id)).run();
      tx.delete(rolePermissions).where(eq(rolePermissions.role, id)).run();
      tx.delete(rolesTable).where(eq(rolesTable.id, id)).run();
      audit(tx, actor.id, "role.deleted", id, { name: name ?? null });
    }, { behavior: "immediate" });
    this.roleNames.delete(id);
    this.customRoles.delete(id);
    this.mentionableRoles.delete(id);
    this.badgeHiddenRoles.delete(id);
    this.roleGrants.delete(id);
    for (const overrides of this.overrides.values()) {
      for (const key of overrides.keys()) if (key.startsWith(`${id}/`)) overrides.delete(key);
    }
    this.clearPermissionCache();
    this.broadcastAll("state.invalidated", {});
    return {};
  }
  private registrationRoles() {
    return [roleIds.Guest, INITIAL_ROLE, ...this.customRoles.keys()].filter((role) =>
      [...this.roleGrants.get(role) ?? []].every((permission) => registrationGrants.has(permission)) &&
      [...this.overrides.values()].every((overrides) =>
        channelPermissions.every((permission) => registrationGrants.has(permission) || overrides.get(`${role}/${permission}`) !== true)));
  }
  get bannerImageUrl() { return this.visibleImage(this.banner); }
  private imageHostAllowed(host: string) {
    const hosts = this.config.server.image_hosts;
    return !hosts.length || hosts.includes(host.toLowerCase());
  }
  private imageUrl(value: string) {
    const url = URL.parse(value);
    if (!url || url.protocol !== "https:" || url.username || url.password || url.href.length > 512) fail("INVALID_REQUEST");
    if (!this.imageHostAllowed(url.hostname)) {
      throw new ProtocolError("FORBIDDEN", "Images must come from a host this server allows.");
    }
    return url.href;
  }
  // Stored URLs are rechecked so tightening server.image_hosts takes effect immediately.
  private visibleImage(value: string | null) {
    const url = value ? URL.parse(value) : null;
    return url && this.imageHostAllowed(url.hostname) ? value : null;
  }
  get targetAudioBitrate() {
    return process.env.VOICE_MEDIA_TARGET_AUDIO_BITRATE !== undefined ? this.config.media.target_audio_bitrate :
      this.defaultAudioBitrate ?? this.config.media.target_audio_bitrate;
  }
  get maxAttachmentBytes() {
    return this.maxAttachmentMiB * bytesPerMiB;
  }
  serverPreferences(accountId: string) {
    const actor = this.authorize(accountId, "manageSettings");
    const canSetDefaultRole = this.allowed(actor, "manageRoles");
    return { motd: this.motd, motdHtml: this.motdHtml, defaultRole: this.defaultRole, canSetDefaultRole,
      defaultRoles: canSetDefaultRole ? this.registrationRoles().filter((role) => this.canManageRole(actor, role)) : [],
      defaultAudioBitrate: this.defaultAudioBitrate, configuredAudioBitrate: this.config.media.target_audio_bitrate,
      audioBitrateLocked: process.env.VOICE_MEDIA_TARGET_AUDIO_BITRATE !== undefined,
      maxAttachmentMiB: this.maxAttachmentMiB, maxSupportedAttachmentMiB,
      afkTimeoutMinutes: this.afkTimeoutMinutes, maxAfkTimeoutMinutes };
  }
  saveServerPreferences(accountId: string, changes: typeof httpBodies.serverPreferences.static) {
    const actor = this.authorize(accountId, "manageSettings");
    const motd = changes.motd?.trim() ?? this.motd;
    // New text without markup is plain, so formatting from the previous message is dropped.
    const motdHtml = !motd ? "" : changes.motdHtml !== undefined ? sanitizeChatHtml(changes.motdHtml) ?? ""
      : changes.motd !== undefined && motd !== this.motd ? "" : this.motdHtml;
    const defaultRole = changes.defaultRole?.trim() ?? this.defaultRole;
    const bitrate = changes.defaultAudioBitrate === undefined ? this.defaultAudioBitrate : changes.defaultAudioBitrate;
    const attachmentMiB = changes.maxAttachmentMiB ?? this.maxAttachmentMiB;
    const afkTimeoutMinutes = changes.afkTimeoutMinutes ?? this.afkTimeoutMinutes;
    if (defaultRole !== this.defaultRole) {
      this.require(actor, "manageRoles");
      if (!this.registrationRoles().includes(defaultRole) || !this.canManageRole(actor, defaultRole)) fail("FORBIDDEN");
    }
    if (bitrate !== this.defaultAudioBitrate && process.env.VOICE_MEDIA_TARGET_AUDIO_BITRATE !== undefined) fail("FORBIDDEN");
    this.db.transaction((tx) => {
      if (motdHtml !== this.motdHtml) {
        if (motdHtml) tx.insert(settings).values({ key: "motdHtml", value: motdHtml })
          .onConflictDoUpdate({ target: settings.key, set: { value: motdHtml } }).run();
        else tx.delete(settings).where(eq(settings.key, "motdHtml")).run();
      }
      if (motd !== this.motd || motdHtml !== this.motdHtml) {
        tx.insert(settings).values({ key: "motd", value: motd }).onConflictDoUpdate({ target: settings.key, set: { value: motd } }).run();
        audit(tx, actor.id, "server.motd_changed", null, { enabled: Boolean(motd) });
      }
      if (defaultRole !== this.defaultRole) {
        tx.insert(settings).values({ key: DEFAULT_ROLE_KEY, value: defaultRole })
          .onConflictDoUpdate({ target: settings.key, set: { value: defaultRole } }).run();
        audit(tx, actor.id, "server.default_role_changed", null, { previousRole: this.defaultRole, role: defaultRole,
          previousRoleName: this.roleNames.get(this.defaultRole) ?? null, roleName: this.roleNames.get(defaultRole) ?? null });
      }
      if (bitrate !== this.defaultAudioBitrate) {
        const key = "defaultAudioBitrate";
        if (bitrate === null) tx.delete(settings).where(eq(settings.key, key)).run();
        else tx.insert(settings).values({ key, value: String(bitrate) })
          .onConflictDoUpdate({ target: settings.key, set: { value: String(bitrate) } }).run();
        audit(tx, actor.id, "server.voice_quality_changed", null, { previousBitrate: this.defaultAudioBitrate, bitrate });
      }
      if (attachmentMiB !== this.maxAttachmentMiB) {
        const key = "maxAttachmentMiB";
        tx.insert(settings).values({ key, value: String(attachmentMiB) })
          .onConflictDoUpdate({ target: settings.key, set: { value: String(attachmentMiB) } }).run();
        audit(tx, actor.id, "server.attachment_limit_changed", null, {
          previousMaxAttachmentMiB: this.maxAttachmentMiB, maxAttachmentMiB: attachmentMiB,
        });
      }
      if (afkTimeoutMinutes !== this.afkTimeoutMinutes) {
        const key = "afkTimeoutMinutes";
        tx.insert(settings).values({ key, value: String(afkTimeoutMinutes) })
          .onConflictDoUpdate({ target: settings.key, set: { value: String(afkTimeoutMinutes) } }).run();
        audit(tx, actor.id, "server.afk_timeout_changed", null, {
          previousAfkTimeoutMinutes: this.afkTimeoutMinutes, afkTimeoutMinutes,
        });
      }
    }, { behavior: "immediate" });
    const updateSnapshot = motd !== this.motd || motdHtml !== this.motdHtml || bitrate !== this.defaultAudioBitrate || attachmentMiB !== this.maxAttachmentMiB;
    this.motd = motd;
    this.motdHtml = motdHtml;
    this.defaultRole = defaultRole;
    this.defaultAudioBitrate = bitrate;
    this.maxAttachmentMiB = attachmentMiB;
    if (afkTimeoutMinutes !== this.afkTimeoutMinutes) {
      // A new timeout counts from now, so lowering it does not sweep everyone into AFK at once.
      const now = Date.now();
      for (const connection of this.connected.values()) connection.lastActiveAt = now;
      this.afkTimeoutMinutes = afkTimeoutMinutes;
    }
    if (updateSnapshot) this.broadcastAll("state.invalidated", {});
    return this.serverPreferences(accountId);
  }
  listAudit(accountId: string, filters: { before?: number | string; actorId?: string; prefix?: string }) {
    this.authorize(accountId, "viewAdmin");
    const { before, actorId, prefix } = filters;
    const rows = this.db.select({ event: auditEvents, actorName: auditActor.displayName,
      targetAccountName: auditTarget.displayName, targetChannelName: channels.name, targetRoleName: rolesTable.name })
      .from(auditEvents)
      .leftJoin(auditActor, eq(auditEvents.actorId, auditActor.id))
      .leftJoin(auditTarget, eq(auditEvents.targetId, auditTarget.id))
      .leftJoin(channels, eq(auditEvents.targetId, channels.id))
      .leftJoin(rolesTable, eq(auditEvents.targetId, rolesTable.id))
      .where(and(before === undefined ? undefined : lt(auditEvents.id, Number(before)),
        actorId ? eq(auditEvents.actorId, actorId) : undefined,
        prefix ? like(auditEvents.action, prefix + ".%") : undefined))
      .orderBy(desc(auditEvents.id)).limit(101).all();
    const events = rows.slice(0, 100).map(({ event, actorName, targetAccountName, targetChannelName, targetRoleName }) =>
      ({ ...event, actorName, targetName: targetAccountName ?? targetChannelName ?? targetRoleName }));
    return { events, next: rows.length > 100 ? events.at(-1)!.id : null };
  }
  async metrics(accountId: string) {
    this.authorize(accountId, "viewAdmin");
    const bandwidth = await this.media.bandwidth();
    this.authorize(accountId, "viewAdmin");
    const { limits, messaging, server } = this.config;
    const bytes = (value: unknown) => Number(value ?? 0);
    const messageBytes = this.db.select({ bytes: storedMessageUsage.bytes }).from(storedMessageUsage).get()?.bytes ?? 0;
    const attachmentBytes = attachmentUsage(this.db, "").total;
    const hostedBytes = this.db.select({ bytes: hostedAccountUsage.bytes }).from(hostedAccountUsage).get()?.bytes ?? 0;
    const hosted = this.db.select({ total: count() }).from(hostedAccounts).get()?.total ?? 0;
    const [[databaseBytes] = []] = this.db.values<[number]>(sql`select page_count * page_size from pragma_page_count(), pragma_page_size()`);
    return {
      sampledAt: Date.now(),
      connections: { users: this.online.size, connections: this.connected.size, voiceChannels: this.memberships.size,
        maxUsers: server.max_users },
      bandwidth: { ...bandwidth, egressLimit: this.config.media.max_rtp_egress_bitrate },
      storage: {
        messages: { used: messageBytes, limit: messaging.stored_message_bytes },
        attachments: { used: attachmentBytes, limit: limits.stored_attachment_bytes, enabled: messaging.persistence },
        hostedAccounts: { used: hostedBytes, limit: limits.hosted_account_bytes, accounts: hosted, accountLimit: limits.hosted_accounts,
          registration: this.config["remote-account-host"].registration },
        customEmojis: { ...this.customEmojis.usage(), limit: limits.stored_custom_emoji_bytes,
          countLimit: limits.custom_emoji_count },
        database: { bytes: bytes(databaseBytes) },
      },
    };
  }
  setBanner(accountId: string, url: string | null) {
    const actor = this.authorize(accountId, "manageSettings");
    const bannerImageUrl = url === null ? null : this.imageUrl(url);
    this.db.transaction((tx) => {
      const key = "bannerImageUrl";
      if (bannerImageUrl === null) tx.delete(settings).where(eq(settings.key, key)).run();
      else tx.insert(settings).values({ key, value: bannerImageUrl })
        .onConflictDoUpdate({ target: settings.key, set: { value: bannerImageUrl } }).run();
      audit(tx, actor.id, "server.banner_changed", null);
    }, { behavior: "immediate" });
    this.banner = bannerImageUrl;
    this.broadcastAll("state.invalidated", {});
    return { bannerImageUrl };
  }
  private subordinate(actor: Account, target: Account) {
    if (target.id === actor.id || this.effectiveRank(actor) <= this.effectiveRank(target)) fail("FORBIDDEN");
  }
  /** Banning is reserved for accounts that cannot themselves ban other users. */
  private canBan(actor: Account, target: { id: string; roles: readonly Role[] }) {
    return target.id !== actor.id && this.effectiveRank(target) < this.effectiveRank(actor) && !this.allowed(target, "ban");
  }
  private channel(id: string) { return this.catalog.get(id) ?? fail("NOT_FOUND"); }
  private channelMember(peer: Peer) { return peer.channelId ? this.channel(peer.channelId) : fail("FORBIDDEN"); }
  private peer(id: string) {
    return this.connected.get(id) ?? fail("NOT_FOUND");
  }
  private member(peer: Peer) {
    const { id, displayName, role, roles, badge } = peer.account!;
    return { connectionId: peer.id, accountId: id, displayName, role, roles, badge,
      afk: peer.afk, afkMessage: peer.afk ? peer.afkMessage : "",
      muted: peer.muted || peer.afk, deafened: peer.deafened || peer.afk, adminMuted: peer.adminMuted || peer.placementMuted,
      adminDeafened: peer.adminDeafened };
  }
  connectionInfo(session: Session, connectionId: string) {
    const peer = this.peer(connectionId);
    const channel = peer.channelId ? this.catalog.get(peer.channelId) : undefined;
    const canSeeChannel = channel && this.allowed(this.auth.account(session.accountId), "join", channel);
    if (peer.session?.id !== session.id && !canSeeChannel) fail("NOT_FOUND");
    return { displayName: peer.account!.displayName, channelName: canSeeChannel ? channel.name : null,
      connectedSeconds: Math.floor((performance.now() - peer.connectedAt) / 1000), latencyMs: peer.latencyMs };
  }
  private snapshot(peer: Peer) {
    const account = peer.account!;
    const joinedChannel = peer.channelId ? this.channel(peer.channelId) : undefined;
    const canSpeak = !!joinedChannel && this.canSpeak(peer, joinedChannel);
    const canSendText = !!joinedChannel && this.allowed(account, "text", joinedChannel);
    const canWhisper = canSpeak && this.allowed(account, "whisper", joinedChannel);
    const visible = [...this.catalog.values()].filter((channel) => this.canJoin(peer, channel));
    const visibleIds = new Set(visible.map(({ id }) => id));
    const parentIds = new Set([...this.catalog.values()].map(({ parentId }) => parentId));
    const lowerRoles = this.lowerRoles(account);
    const { totalUsers } = this.db.select({ totalUsers: count() }).from(accounts).get()!;
    return { connectionId: peer.id, account, channelId: peer.channelId, totalUsers,
      whispers: peer.channelId ? this.media.whispers(peer.channelId) : [],
      screens: peer.channelId ? this.media.screens(peer.channelId) : [],
      cameras: peer.channelId ? this.media.cameras(peer.channelId) : [],
      canSendText,
      canAttachFiles: canSendText && this.allowed(account, "attachFiles", joinedChannel),
      directMessages: { maxBytes: this.directMessages.maxBytes, persistent: this.config.messaging.persistence,
        offlineDelivery: true, canSend: this.allowed(account, "sendDirectMessages"),
        canAttachFiles: this.allowed(account, "sendDirectMessages") && this.allowed(account, "attachFiles") },
      pokeMaxLength,
      canShareScreen: canSpeak && this.allowed(account, "shareScreen", joinedChannel),
      canUseCamera: canSpeak && this.allowed(account, "useCamera", joinedChannel),
      channels: visible.sort(compareChannels).map(
        (channel) => {
          const { id, name, parentId, description, position, capacity, temporary, passwordHash, backgroundImageUrl, icon } = channel;
          const canEdit = this.allowed(account, "editChannels", channel);
          return { id, name, parentId: parentId && visibleIds.has(parentId) ? parentId : null, description, position, capacity,
            temporary, passwordRequired: !!passwordHash, backgroundImageUrl: this.visibleImage(backgroundImageUrl), icon, audioBitrate: channel.audioBitrate,
            canWhisperTo: id !== peer.channelId && canWhisper && this.allowed(account, "speak", channel) &&
              this.allowed(account, "whisper", channel),
            canSetAudioBitrate: this.allowed(account, "manageSettings") && canEdit,
            canDeleteMessages: this.allowed(account, "deleteChannels", channel),
            ...this.chatPermissions(peer, channel),
            canEdit, canReparent: canEdit && id !== LOBBY,
            canDelete: id !== LOBBY && !parentIds.has(id) && this.allowed(account, "removeChannels", channel),
            canSetPassword: id !== LOBBY && canEdit,
            canMute: this.allowed(account, "mute") && this.allowed(account, "mute", channel),
            canMove: this.allowed(account, "move", channel),
            canManagePermissions: this.canManageChannelPermissions(account, channel) };
        }),
      presence: [...this.online.values()].map((connections) => {
        const { id, displayName, avatarId } = connections.values().next().value!.account!;
        return { accountId: id, displayName, avatarId, connections: connections.size };
      }),
      members: peer.channelId ? [...(this.memberships.get(peer.channelId) ?? [])].map((member) => this.member(member)) : [],
      channelMembers: Object.fromEntries(visible.filter(({ id }) => this.memberships.has(id)).map(({ id }) =>
        [id, [...this.memberships.get(id)!].map((member) => this.treeMember(member, id))])),
      serverPermissions: permissions.filter((permission) => this.allowed(account, permission)),
      lowerRoles,
      assignableRoles: this.allowed(account, "manageRoles") ? lowerRoles.filter((role) => this.holdsRoleGrants(account, role)) : [],
      ...this.allowed(account, "manageRoles") ? { accountsRevision: this.accountsRevision } : {},
      bannerImageUrl: this.bannerImageUrl,
      motd: this.motd,
      ...this.motdHtml ? { motdHtml: this.motdHtml } : {},
      targetAudioBitrate: this.targetAudioBitrate,
      messageHistoryCursor: true,
      maxAttachmentBytes: this.maxAttachmentBytes,
      canReorderChannels: visible.some((channel) => this.allowed(account, "editChannels", channel)),
      mentionableRoles: [...this.mentionableRoles],
      /** Every role's name, highest rank first. Everything else refers to roles by ID. */
      roles: this.rolesByRank().map((id) => ({ id, name: this.roleNames.get(id)!, mentionable: this.mentionableRoles.has(id),
        badgeHidden: this.badgeHiddenRoles.has(id), builtIn: !this.customRoles.has(id) })),
      customEmojiCatalog: true,
      ...this.customEmojis.usage().count <= customEmojiPage ? { customEmojis: this.customEmojis.list() } : {},
    };
  }
  private leave(peer: Peer) {
    const channelId = peer.channelId;
    if (!channelId) return;
    peer.channelId = null;
    peer.placedChannelId = null;
    peer.placementMuted = false;
    peer.membershipEpoch++;
    audit(this.db, peer.account!.id, "voice.left", channelId, { channelName: this.catalog.get(channelId)?.name ?? null });
    const members = this.memberships.get(channelId);
    members?.delete(peer);
    this.broadcastVisible(channelId, "channel.member", { channelId, connectionId: peer.id, left: true });
    this.media.detach(peer.id);
    this.broadcast(members, "channel.userLeft", { channelId, connectionId: peer.id, accountId: peer.account!.id });
    if (!members?.size) {
      this.memberships.delete(channelId);
      this.media.releaseRoom(channelId);
      if (this.catalog.get(channelId)?.temporary) this.removeChannel(channelId);
    }
    if (peer.viewChannelId === channelId && this.catalog.get(channelId)?.passwordHash) this.unview(peer, true);
  }
  private requireChannelCapacity(channel: Channel, incoming: number) {
    if (incoming && (this.memberships.get(channel.id)?.size ?? 0) + incoming >
      Math.min(channel.capacity ?? Infinity, this.config.limits.users_per_channel)) fail("LIMIT");
  }
  private join(peer: Peer, channel: Channel) {
    if (peer.channelId === channel.id) return;
    this.requireChannelCapacity(channel, 1);
    const members = this.memberships.get(channel.id) ?? new Set<Peer>();
    this.leave(peer);
    if (peer.closed || !this.catalog.has(channel.id)) fail("CONFLICT");
    peer.channelId = channel.id;
    peer.membershipEpoch++;
    members.add(peer);
    this.memberships.set(channel.id, members);
    audit(this.db, peer.account!.id, "voice.joined", channel.id, { channelName: channel.name });
    this.broadcastVisible(channel.id, "channel.member", { channelId: channel.id, ...this.treeMember(peer, channel.id) });
    this.broadcast(members, "channel.userJoined", { channelId: channel.id, ...this.member(peer) }, peer);
  }
  private recheck(peer: Peer) {
    const viewed = peer.viewChannelId ? this.catalog.get(peer.viewChannelId) : undefined;
    if (peer.viewChannelId && (!viewed || !this.canChat(peer, viewed))) this.unview(peer, true);
    if (!peer.channelId || peer.closed) return;
    const channel = this.channel(peer.channelId);
    if (!this.canJoin(peer, channel)) {
      this.leave(peer);
      this.event(peer, "channel.changed", { channelId: null });
      return;
    }
    const account = peer.account!;
    const canSpeak = this.canSpeak(peer, channel);
    if (!canSpeak) this.media.stopSending(peer.id);
    this.media.recheckVideo(peer.id, (source) => canSpeak && this.allowed(account, videoPermissions[source], channel));
    if (canSpeak) this.media.recheckWhispers(peer.id, (whisper) => this.canWhisper(peer, whisper));
  }
  private canWhisper(peer: Peer, { channelId, passwordHash }: WhisperRoute) {
    const channel = this.catalog.get(channelId);
    const account = peer.account!;
    return !!peer.channelId && !!channel && channel.id !== peer.channelId && channel.passwordHash === passwordHash &&
      Boolean(this.memberships.get(channelId)?.size) && this.allowed(account, "join", channel) &&
      this.allowed(account, "speak", channel) && this.allowed(account, "whisper", channel) &&
      this.allowed(account, "whisper", this.channel(peer.channelId));
  }
  private recheckAll() {
    for (const group of this.online.values()) for (const peer of [...group]) this.recheck(peer);
    this.broadcastAll("state.invalidated", {});
  }
  private removeChannel(id: string, actor?: string) {
    const name = this.channel(id).name;
    this.db.transaction((tx) => {
      tx.delete(channels).where(eq(channels.id, id)).run();
      audit(tx, actor ?? null, "channel.deleted", id, { channelName: name });
    }, { behavior: "immediate" });
    this.catalog.delete(id);
    this.overrides.delete(id);
    this.clearPermissionCache();
    for (const peer of [...(this.memberships.get(id) ?? [])]) {
      this.leave(peer);
      this.event(peer, "channel.changed", { channelId: null });
    }
    for (const peer of [...(this.viewers.get(id) ?? [])]) this.unview(peer, true);
    this.media.releaseRoom(id);
    this.liveText.removeMatching((message) => message.channelId === id);
    for (const [messageId, entry] of this.liveAttachments) {
      if (entry.message.channelId === id) this.removeLiveAttachment(messageId);
    }
    this.broadcastAll("state.invalidated", {});
  }

  private password<T>(accountId: string, run: () => Promise<T>) { return this.passwordWork.run(accountId, run); }
  reorderChannel(accountId: string, { channelId, targetId, placement, parentId: expectedParentId }: typeof httpBodies.channelOrder.static) {
    // Ordering requires edit access and visibility in both channels.
    const actor = this.auth.account(accountId);
    const source = this.channel(channelId);
    const target = this.channel(targetId);
    this.require(actor, "join", source);
    this.require(actor, "join", target);
    this.require(actor, "editChannels", source);
    this.require(actor, "editChannels", target);
    const parentId = placement === "inside" ? target.id : target.parentId;
    if (expectedParentId !== undefined && expectedParentId !== parentId) fail("CONFLICT");
    if (placement !== "inside" && expectedParentId === undefined && source.parentId !== parentId) fail("CONFLICT");
    if (placement === "inside" && source === target) fail("CONFLICT");
    if (source === target) return {};
    const reparenting = source.parentId !== parentId;
    if (reparenting) this.authorizeReparent(actor, source, parentId ? this.channel(parentId) : undefined);
    const siblings = [...this.catalog.values()].filter((channel) => channel.parentId === parentId && channel !== source)
      .sort(compareChannels);
    const index = placement === "inside" ? siblings.length : siblings.indexOf(target) + (placement === "after" ? 1 : 0);
    siblings.splice(index, 0, source);
    const changes = siblings.flatMap((channel, position) =>
      channel.position === position && channel.parentId === parentId ? [] : [{ ...channel, position, parentId }]);
    if (!changes.length) return {};
    this.db.transaction((tx) => {
      for (const { id, position, parentId } of changes) tx.update(channels).set({ position, parentId }).where(eq(channels.id, id)).run();
      audit(tx, actor.id, "channel.reordered", source.id, { channelName: source.name, placement, relativeTo: target.name });
    }, { behavior: "immediate" });
    for (const channel of changes) this.catalog.set(channel.id, channel);
    this.clearPermissionCache();
    if (reparenting) this.recheckAll();
    else this.broadcastAll("state.invalidated", {});
    return {};
  }
  private authorizeReparent(actor: Account, current: Channel, parent: Channel | undefined) {
    const previousParent = current.parentId ? this.channel(current.parentId) : undefined;
    this.require(actor, "join", current);
    // Check visibility and edit access in each existing parent.
    for (const scope of [previousParent, parent]) {
      if (!scope) continue;
      this.require(actor, "join", scope);
      this.require(actor, "editChannels", scope);
    }
    const subtree = this.validateChannelParent(current.id, parent, current);
    if (actor.roles.includes(roleIds.Owner)) return;
    const moved = { ...current, parentId: parent?.id ?? null };
    const inheritedRoles = new Map<Permission, Set<Role>>();
    for (const root of [previousParent, parent]) {
      for (let ancestor = root; ancestor; ancestor = this.channelParent(ancestor)) {
        for (const key of this.overrides.get(ancestor.id)?.keys() ?? []) {
          const [role, permission] = key.split("/") as [Role, Permission];
          if (role === roleIds.Owner) continue;
          const held = inheritedRoles.get(permission) ?? new Set<Role>();
          held.add(role);
          inheritedRoles.set(permission, held);
        }
      }
    }

    for (const permission of inheritedChannelPermissions) {
      const candidates = inheritedRoles.get(permission);
      if (!candidates) continue;
      const checked = new Map<Channel, Set<Role>>();
      const authorizeChange = (held: Role[], changes: (scope: Channel) => boolean) => {
        for (const scope of subtree) {
          if (!changes(scope)) continue;
          const checkedRoles = checked.get(scope) ?? new Set<Role>();
          for (const role of held) {
            if (checkedRoles.has(role)) continue;
            this.requireRolePermissionChange(actor, role, permission);
            this.requireChannelRoleScope(actor, scope, role, permission);
            this.requireChannelRoleScope(actor, scope, role, permission, moved);
            checkedRoles.add(role);
          }
          checked.set(scope, checkedRoles);
        }
      };
      const allows: Role[] = [];
      const denies: Role[] = [];
      for (const role of candidates) {
        const held = [role];
        const before = this.channelOverride(held, permission, current);
        const after = this.channelOverride(held, permission, current, moved);
        if (before === true || after === true) allows.push(role);
        if (before === false || after === false) denies.push(role);
        if (before === after) continue;
        // An inherited deny can mask another role's server-wide grant.
        const global = this.roleGrants.get(role)?.has(permission) ?? false;
        if (before !== false && after !== false && (before ?? global) === (after ?? global)) continue;
        authorizeChange(held, (scope) => this.channelOverride(held, permission, scope) !==
          this.channelOverride(held, permission, scope, moved));
      }

      // A combined decision that differs after a move has a witness of at most two roles:
      // the role granting access on one side and the role whose nearer deny blocks it on the other.
      for (const allow of allows) {
        for (const deny of denies) {
          if (allow === deny) continue;
          const held = [allow, deny];
          const changes = (scope: Channel) => this.rolesAllowed(held, permission, scope) !==
            this.rolesAllowed(held, permission, scope, moved);
          // Closer overrides in the moved subtree can shield the difference seen at its root.
          if (changes(current)) authorizeChange(held, changes);
        }
      }
    }
  }
  private validateChannelParent(id: string, parent: Channel | undefined, current?: Channel) {
    if (id === LOBBY && parent) fail("FORBIDDEN");
    if (parent?.temporary) fail("CONFLICT");
    let depth = 0;
    for (let ancestor = parent; ancestor; ancestor = ancestor.parentId ? this.channel(ancestor.parentId) : undefined) {
      if (ancestor.id === id || ++depth >= 16) fail("CONFLICT");
    }
    if (!current || current.parentId === (parent?.id ?? null)) return [];
    const subtree: Channel[] = [];
    for (const candidate of this.catalog.values()) {
      let child = candidate;
      let descendantDepth = 0;
      while (child.parentId && child.id !== id) {
        child = this.channel(child.parentId);
        descendantDepth++;
      }
      if (child.id === id) {
        if (depth + descendantDepth >= 16) fail("CONFLICT");
        subtree.push(candidate);
      }
    }
    return subtree;
  }
  private canManageChannelPermissions(actor: Account, channel: Channel) {
    return this.allowed(actor, "manageRoles") && this.allowed(actor, "editChannels") &&
      this.allowed(actor, "join", channel) && this.allowed(actor, "editChannels", channel);
  }
  /** Lists each manageable role's override and inherited grant for every channel permission. */
  channelPermissionTable(accountId: string, channelId: string) {
    const actor = this.auth.account(accountId);
    const channel = this.channel(channelId);
    if (!this.canManageChannelPermissions(actor, channel)) fail("FORBIDDEN");
    const parent = channel.parentId ? this.channel(channel.parentId) : undefined;
    const overrides = this.overrides.get(channel.id);
    const listed = this.lowerRoles(actor).filter((role) => this.holdsServerGrants(actor, this.roleGrants.get(role)));
    return {
      editable: channelPermissions.filter((permission) => this.allowed(actor, permission) && this.allowed(actor, permission, channel)),
      roles: listed.map((id) => ({ id, name: this.roleNames.get(id)!, permissions: Object.fromEntries(channelPermissions.map((permission) => [permission, {
        allow: overrides?.get(`${id}/${permission}`) ?? null, inherited: this.roleAllowed(id, permission, parent),
      }])) })),
    };
  }
  /** Applies override changes in order; each is authorised against the state the previous ones left. */
  setChannelPermissions(accountId: string, channelId: string, { changes }: typeof httpBodies.channelPermissions.static) {
    const actor = this.auth.account(accountId);
    const channel = this.channel(channelId);
    if (!this.canManageChannelPermissions(actor, channel)) fail("FORBIDDEN");
    try {
      for (const change of changes) this.overrideChannel(actor, channel, change);
    } finally { this.recheckAll(); }
    return this.channelPermissionTable(accountId, channelId);
  }
  private overrideChannel(actor: Account, channel: Channel, { role, permission, allow }: { role: Role; permission: Permission; allow: boolean | null }) {
    this.require(actor, "editChannels");
    // Any change to the override reaches the descendants that inherit it, even when this role's own result stays the
    // same, because combined with other held roles an override can still decide the outcome.
    const changed = (this.overrides.get(channel.id)?.get(`${role}/${permission}`) ?? null) !== allow;
    this.authorizeRolePermissionChange(actor, channel, role, permission, changed);
    if (role === this.defaultRole && allow && !registrationGrants.has(permission)) {
      throw new ProtocolError("CONFLICT", "Choose a different default role before granting elevated permissions to this role.");
    }
    const key = `${role}/${permission}`;
    const overrides = this.overrides.get(channel.id) ?? new Map<string, boolean>();
    if ((overrides.get(key) ?? null) === allow) return;
    this.db.transaction((tx) => {
      if (allow === null) tx.delete(channelOverrides).where(and(eq(channelOverrides.channelId, channel.id),
        eq(channelOverrides.role, role), eq(channelOverrides.permission, permission))).run();
      else tx.insert(channelOverrides).values({ channelId: channel.id, role, permission, allow }).onConflictDoUpdate({
        target: [channelOverrides.channelId, channelOverrides.role, channelOverrides.permission], set: { allow },
      }).run();
      audit(tx, actor.id, "channel.permission_changed", channel.id, { channelName: channel.name, role, permission, allow });
    }, { behavior: "immediate" });
    if (allow === null) overrides.delete(key);
    else overrides.set(key, allow);
    this.overrides.set(channel.id, overrides);
    this.clearPermissionCache();
  }
  private authorizeRolePermissionChange(actor: Account, channel: Channel, role: Role, permission: Permission, affectsDescendants: boolean) {
    this.requireRolePermissionChange(actor, role, permission);
    if (actor.roles.includes(roleIds.Owner)) return;
    this.requireChannelRoleScope(actor, channel, role, permission);
    if (!affectsDescendants) return;

    // A nearer override shields its channel and subtree from this change.
    const key = `${role}/${permission}`;
    for (const descendant of this.catalog.values()) {
      let current = descendant;
      while (current !== channel && current.parentId && !this.overrides.get(current.id)?.has(key)) {
        current = this.channel(current.parentId);
      }
      if (current === channel && descendant !== channel) this.requireChannelRoleScope(actor, descendant, role, permission);
    }
  }

  private requireRolePermissionChange(actor: Account, role: Role, permission: Permission) {
    this.require(actor, "manageRoles");
    this.require(actor, permission);
    if (this.rank(role) >= this.effectiveRank(actor) || !this.holdsServerGrants(actor, this.roleGrants.get(role))) fail("FORBIDDEN");
  }

  private requireChannelRoleScope(actor: Account, scope: Channel, role: Role, permission: Permission, reparented?: Channel) {
    this.require(actor, "join", scope, reparented);
    this.require(actor, "editChannels", scope, reparented);
    this.require(actor, permission, scope, reparented);
    for (const grant of inheritedChannelPermissions) {
      if (this.rolesAllowed([role], grant, scope, reparented)) this.require(actor, grant, scope, reparented);
    }
  }
  private async changeChannel(peer: Peer, payload: ChannelChange) {
    const id = "channelId" in payload ? payload.channelId : randomUUID();
    const current = "channelId" in payload ? this.channel(id) : undefined;
    const permission = current ? "editChannels" : "createChannels";
    const authorize = () => {
      const actor = this.verify(peer);
      if (current && this.channel(current.id) !== current) fail("CONFLICT");
      const parentId = payload.parentId !== undefined ? payload.parentId : current?.parentId ?? null;
      const parent = parentId ? this.channel(parentId) : undefined;
      this.require(actor, permission, current ?? parent);
      if (current?.id === LOBBY && (payload.password || payload.capacity !== undefined && payload.capacity !== null)) fail("FORBIDDEN");
      if (!current && this.catalog.size >= this.config.limits.max_channels) fail("LIMIT");
      if (current && current.parentId !== parentId) this.authorizeReparent(actor, current, parent);
      else this.validateChannelParent(id, parent);
      return { actor, parentId };
    };
    authorize();
    const image = payload.backgroundImageUrl;
    const backgroundImageUrl = image === undefined ? current?.backgroundImageUrl ?? null : image === null ? null : this.imageUrl(image);
    const icon = payload.icon === undefined ? current?.icon ?? null : payload.icon?.trim() || null;
    const passwordHash = payload.password === undefined ? current?.passwordHash ?? null : payload.password === null ? null :
      await this.password(peer.account!.id, () => Bun.password.hash(payload.password!, { algorithm: "argon2id", memoryCost: 19456, timeCost: 2 }));
    const { actor, parentId } = authorize();
    if (payload.audioBitrate !== undefined) this.require(actor, "manageSettings");
    const channel = {
      id, parentId, name: payload.name?.trim() ?? current!.name, description: payload.description ?? current?.description ?? "",
      position: payload.position ?? current?.position ?? 0, capacity: payload.capacity !== undefined ? payload.capacity : current?.capacity ?? null,
      temporary: "temporary" in payload ? !!payload.temporary : current?.temporary ?? false, passwordHash, backgroundImageUrl, icon,
      audioBitrate: payload.audioBitrate !== undefined ? payload.audioBitrate : current?.audioBitrate ?? null,
    };
    if (channel.temporary && !current) this.require(actor, "join", channel);
    this.db.transaction((tx) => {
      tx.insert(channels).values(channel).onConflictDoUpdate({ target: channels.id, set: channel }).run();
      audit(tx, actor.id, current ? "channel.edited" : "channel.created", id, { channelName: channel.name });
    }, { behavior: "immediate" });
    this.catalog.set(id, channel);
    this.clearPermissionCache();
    if (channel.temporary && !current) {
      try { this.join(peer, channel); } catch (error) { this.removeChannel(id); throw error; }
    }
    this.recheckAll();
    return { channelId: id, state: this.snapshot(peer) };
  }

  /**
   * Members and outside readers share text access: anyone who may join and use text there,
   * except that a password-protected channel is only readable from inside it.
   */
  private canChat(peer: Peer, channel: Channel) {
    const account = peer.account!;
    return this.canJoin(peer, channel) && this.allowed(account, "text", channel) &&
      (peer.channelId === channel.id || !channel.passwordHash);
  }
  private chatPermissions(peer: Peer, channel: Channel) {
    const canChat = this.canChat(peer, channel);
    return { canChat, canAttachFiles: canChat && this.allowed(peer.account!, "attachFiles", channel),
      messagePins: this.config.messaging.persistence, messageSearch: this.config.messaging.persistence,
      messageReactions: this.config.messaging.persistence,
      canPinMessages: this.config.messaging.persistence && canChat && this.allowed(peer.account!, "pinMessages", channel) };
  }
  private textChannel(peer: Peer, channelId: string) {
    const channel = this.channel(channelId);
    if (!this.canChat(peer, channel)) fail("FORBIDDEN");
    return channel;
  }
  /** Connections that receive a channel's chat events: its members and its outside readers. */
  private chatAudience(channel: Channel) {
    const audience = new Set([...(this.memberships.get(channel.id) ?? []), ...(this.viewers.get(channel.id) ?? [])]);
    return [...audience].filter((peer) => this.canChat(peer, channel));
  }
  private view(peer: Peer, channelId: string | null) {
    if (channelId) this.textChannel(peer, channelId);
    if (peer.viewChannelId === channelId) return;
    this.unview(peer);
    if (!channelId) return;
    peer.viewChannelId = channelId;
    const viewers = this.viewers.get(channelId) ?? new Set<Peer>();
    viewers.add(peer);
    this.viewers.set(channelId, viewers);
  }
  private unview(peer: Peer, notify = false) {
    const channelId = peer.viewChannelId;
    if (!channelId) return;
    peer.viewChannelId = null;
    const viewers = this.viewers.get(channelId);
    viewers?.delete(peer);
    if (!viewers?.size) this.viewers.delete(channelId);
    if (notify) this.event(peer, "channel.viewEnded", { channelId });
  }
  private storedChannelMessages() {
    return this.db.select({ message: messages, senderName: accounts.displayName })
      .from(messages).innerJoin(accounts, eq(accounts.id, messages.senderId));
  }
  private history(peer: Peer, { channelId, before, beforeId }: { channelId: string; before?: number; beforeId?: string }) {
    const channel = this.textChannel(peer, channelId);
    if (beforeId !== undefined && before === undefined) fail("INVALID_REQUEST");
    if (!this.config.messaging.persistence) return [];
    const rows = this.storedChannelMessages().where(and(eq(messages.channelId, channel.id), gte(messages.createdAt, this.messageStorage.channelCutoff()),
      before === undefined ? undefined : beforeId === undefined ? lt(messages.createdAt, before)
        : sql`(${messages.createdAt}, ${messages.id}) < (${before}, ${beforeId})`))
      .orderBy(desc(messages.createdAt), desc(messages.id)).limit(100).all();
    const page = [];
    let bytes = 0;
    for (const entry of this.messagePayloads(rows, peer.account!.id)) {
      bytes += Buffer.byteLength(JSON.stringify(entry)) + 1;
      // Leave room for the response envelope within the desktop client's 256 KiB frame limit.
      if (bytes > 240 * 1024) break;
      page.push(entry);
    }
    return page;
  }
  private pinnedMessages(peer: Peer, { channelId, before }: { channelId: string; before?: { id: string; pinnedAt: number } }) {
    const channel = this.textChannel(peer, channelId);
    if (!this.config.messaging.persistence) return { messages: [], next: null };
    const rows = this.db.select({ id: messages.id, senderId: messages.senderId, senderName: accounts.displayName, createdAt: messages.createdAt, pinnedAt: messages.pinnedAt,
      text: sql<string>`substr(${messages.text}, 1, 240)`, attachmentName: attachments.name, stickerId: messages.stickerId })
      .from(messages).innerJoin(accounts, eq(accounts.id, messages.senderId)).leftJoin(attachments, and(eq(attachments.messageId, messages.id), eq(attachments.position, 0)))
      .where(and(eq(messages.channelId, channel.id), gte(messages.createdAt, this.messageStorage.channelCutoff()), isNotNull(messages.pinnedAt),
        before && sql`(${messages.pinnedAt}, ${messages.id}) < (${before.pinnedAt}, ${before.id})`))
      .orderBy(desc(messages.pinnedAt), desc(messages.id)).limit(51).all();
    const page = rows.slice(0, 50).map(({ stickerId, ...message }) => ({ ...message, ...(stickerId ? { stickerId } : {}) }));
    const last = page.at(-1);
    return { messages: page, next: rows.length > page.length && last ? { id: last.id, pinnedAt: last.pinnedAt } : null };
  }
  private async searchMessages(peer: Peer, { channelId, query, before }: Extract<Request, { type: "message.search" }>["payload"]) {
    const channel = this.textChannel(peer, channelId);
    const term = query.trim();
    if (!this.config.messaging.persistence || !term) return { messages: [], next: null };
    const page = await this.messageSearch.run(peer.account!.id, { channelId: channel.id, term, cutoff: this.messageStorage.channelCutoff(), before });
    this.verify(peer);
    this.textChannel(peer, channelId);
    return page;
  }
  private messageContext(peer: Peer, { channelId, messageId }: { channelId: string; messageId: string }) {
    const channel = this.textChannel(peer, channelId);
    if (!this.config.messaging.persistence) fail("NOT_FOUND");
    const inHistory = and(eq(messages.channelId, channel.id), gte(messages.createdAt, this.messageStorage.channelCutoff()));
    const anchor = this.storedChannelMessages().where(and(inHistory, eq(messages.id, messageId))).get();
    if (!anchor) fail("NOT_FOUND");
    const { createdAt } = anchor.message;
    const older = this.storedChannelMessages().where(and(inHistory, sql`(${messages.createdAt}, ${messages.id}) < (${createdAt}, ${messageId})`))
      .orderBy(desc(messages.createdAt), desc(messages.id)).limit(20).all();
    const newer = this.storedChannelMessages().where(and(inHistory, sql`(${messages.createdAt}, ${messages.id}) > (${createdAt}, ${messageId})`))
      .orderBy(messages.createdAt, messages.id).limit(20).all();
    const [target, ...decorated] = this.messagePayloads([anchor, ...older, ...newer], peer.account!.id);
    const olderPayloads = decorated.slice(0, older.length);
    const newerPayloads = decorated.slice(older.length);
    // Leave room for the response envelope within the desktop client's 256 KiB frame limit.
    const sideBudget = Math.floor((240 * 1024 - Buffer.byteLength(JSON.stringify(target))) / 2);
    const neighbors = (side: typeof decorated) => {
      const result: typeof decorated = [];
      let bytes = 0;
      for (const entry of side) {
        bytes += Buffer.byteLength(JSON.stringify(entry)) + 1;
        if (bytes > sideBudget) break;
        result.push(entry);
      }
      return result;
    };
    return [...neighbors(olderPayloads).reverse(), target!, ...neighbors(newerPayloads)];
  }
  private setMessagePin(peer: Peer, { channelId, messageId, pinned }: { channelId: string; messageId: string; pinned: boolean }) {
    const channel = this.textChannel(peer, channelId);
    const actor = peer.account!;
    this.require(actor, "pinMessages", channel);
    if (!this.config.messaging.persistence) fail("CONFLICT");
    const pinnedAt = this.db.transaction((tx) => {
      const message = tx.select({ pinnedAt: messages.pinnedAt }).from(messages).where(and(eq(messages.id, messageId),
        eq(messages.channelId, channel.id), gte(messages.createdAt, this.messageStorage.channelCutoff()))).get();
      if (!message) fail("NOT_FOUND");
      if (Boolean(message.pinnedAt) === pinned) return undefined;
      const pinnedAt = pinned ? Date.now() : null;
      tx.update(messages).set({ pinnedAt }).where(eq(messages.id, messageId)).run();
      return pinnedAt;
    }, { behavior: "immediate" });
    if (pinnedAt !== undefined) this.broadcast(this.chatAudience(channel), "message.pinChanged", { channelId, messageId, pinnedAt });
    return {};
  }
  private messagePayload({ html, pinnedAt, replyToId, stickerId, ...message }: typeof messages.$inferSelect, senderName: string,
    files: AttachmentInfo[] = [],
    extra: { replyTo?: ReplyReference; mentions?: Mentions; reactions?: Reaction[] } = {}) {
    const { replyTo, mentions, reactions } = extra;
    return { ...message, senderName, ...(html ? { html } : {}), ...(files.length ? { attachments: files } : {}), ...(pinnedAt ? { pinnedAt } : {}),
      ...(replyTo ? { replyTo } : replyToId ? { replyTo: { id: replyToId, missing: true as const } } : {}),
      ...(mentions && (mentions.accounts.length || mentions.roles.length) ? { mentions } : {}),
      ...(stickerId ? { stickerId } : {}), ...(reactions?.length ? { reactions } : {}) };
  }
  /** Stored messages with their reply previews, mentions and reactions, as `readerId` sees them. */
  private messagePayloads(rows: StoredMessageRow[], readerId: string) {
    const ids = rows.map(({ message }) => message.id);
    const replyIds = [...new Set(rows.flatMap(({ message }) => message.replyToId ? [message.replyToId] : []))];
    const previews = new Map<string, { channelId: string | null; preview: ReplyPreview }>();
    for (const row of replyIds.length ? this.db.select({ id: messages.id, channelId: messages.channelId, senderId: messages.senderId,
      senderName: accounts.displayName, text: sql<string>`substr(${messages.text}, 1, ${replyPreviewLength})`,
      attachmentName: attachments.name, stickerId: messages.stickerId })
      .from(messages).innerJoin(accounts, eq(accounts.id, messages.senderId)).leftJoin(attachments, and(eq(attachments.messageId, messages.id), eq(attachments.position, 0)))
      .where(and(inArray(messages.id, replyIds), gte(messages.createdAt, this.messageStorage.channelCutoff()))).all() : []) {
      const { channelId, attachmentName, stickerId, ...preview } = row;
      previews.set(row.id, { channelId, preview: { ...preview, ...(attachmentName ? { attachmentName } : {}), ...(stickerId ? { stickerId } : {}) } });
    }
    const files = new Map<string, AttachmentInfo[]>();
    for (const { messageId, name, size } of ids.length ? this.db.select({ messageId: attachments.messageId, name: attachments.name, size: attachments.size })
      .from(attachments).where(inArray(attachments.messageId, ids)).orderBy(attachments.messageId, attachments.position).all() : []) {
      const list = files.get(messageId) ?? [];
      list.push({ name, size });
      files.set(messageId, list);
    }
    const mentions = new Map<string, Mentions>();
    for (const { messageId, kind, target } of ids.length
      ? this.db.select().from(messageMentions).where(inArray(messageMentions.messageId, ids)).all() : []) {
      const entry = mentions.get(messageId) ?? { accounts: [], roles: [] };
      (kind === "account" ? entry.accounts : entry.roles).push(target);
      mentions.set(messageId, entry);
    }
    const reactions = new Map<string, Reaction[]>();
    for (const { messageId, emoji, count: total, me } of ids.length ? this.db.select({ messageId: messageReactions.messageId,
      emoji: messageReactions.emoji, count: count(), me: sql<number>`max(${messageReactions.accountId} = ${readerId})` })
      .from(messageReactions).where(inArray(messageReactions.messageId, ids))
      // Reactions added in the same millisecond keep insertion order.
      .groupBy(messageReactions.messageId, messageReactions.emoji).orderBy(sql`min(${messageReactions.createdAt})`, sql`min(rowid)`).all() : []) {
      const list = reactions.get(messageId) ?? [];
      list.push({ emoji, count: total, me: Boolean(me) });
      reactions.set(messageId, list);
    }
    return rows.map(({ message, senderName }) => {
      const reply = message.replyToId ? previews.get(message.replyToId) : undefined;
      const replyTo = reply?.channelId === message.channelId ? reply.preview : undefined;
      return this.messagePayload(message, senderName, files.get(message.id),
        { replyTo, mentions: mentions.get(message.id), reactions: reactions.get(message.id) });
    });
  }
  /** Resolves the message a new reply answers, which must still be readable in the same channel. */
  private replyTarget(channel: Channel, messageId: string): ReplyPreview {
    if (this.config.messaging.persistence) {
      const row = this.db.select({ id: messages.id, senderId: messages.senderId, senderName: accounts.displayName,
        text: sql<string>`substr(${messages.text}, 1, ${replyPreviewLength})`,
        attachmentName: attachments.name, stickerId: messages.stickerId })
        .from(messages).innerJoin(accounts, eq(accounts.id, messages.senderId)).leftJoin(attachments, and(eq(attachments.messageId, messages.id), eq(attachments.position, 0)))
        .where(and(eq(messages.id, messageId), eq(messages.channelId, channel.id), gte(messages.createdAt, this.messageStorage.channelCutoff()))).get();
      if (!row) fail("INVALID_REQUEST");
      const { attachmentName, stickerId, ...preview } = row;
      return { ...preview, ...(attachmentName ? { attachmentName } : {}), ...(stickerId ? { stickerId } : {}) };
    }
    const live = this.liveAttachment(messageId)?.message ?? this.liveText.get(messageId);
    if (!live?.preview || live.channelId !== channel.id) fail("INVALID_REQUEST");
    return live.preview;
  }
  /** Deduplicates and checks mentions: accounts must exist and roles must be mentionable. */
  private validMentions(mentions: { accounts?: string[]; roles?: string[] } | undefined): Mentions {
    const accountIds = [...new Set(mentions?.accounts ?? [])];
    const roleNames = [...new Set(mentions?.roles ?? [])] as Role[];
    if (roleNames.some((role) => role === roleIds.Owner || !this.mentionableRoles.has(role))) fail("INVALID_REQUEST");
    if (accountIds.length) {
      const { total } = this.db.select({ total: count() }).from(accounts).where(inArray(accounts.id, accountIds)).get()!;
      if (total !== accountIds.length) fail("INVALID_REQUEST");
    }
    return { accounts: accountIds, roles: roleNames };
  }
  private mentionRows(messageId: string, { accounts: accountIds, roles: roleNames }: Mentions) {
    return [...accountIds.map((target) => ({ messageId, kind: "account" as const, target })),
      ...roleNames.map((target) => ({ messageId, kind: "role" as const, target }))];
  }
  /** Notifies mentioned readers wherever they are, since chat events only reach a channel's audience. */
  private notifyMentions(channel: Channel, message: { id: string; senderId: string; text: string }, senderName: string, mentions: Mentions) {
    if (!mentions.accounts.length && !mentions.roles.length) return;
    const accountIds = new Set(mentions.accounts);
    const roleNames = new Set(mentions.roles);
    const recipients = [...this.online.values()].flatMap((group) => [...group]).filter((peer) => {
      const account = peer.account!;
      return account.id !== message.senderId && (accountIds.has(account.id) || account.roles.some((role) => roleNames.has(role))) &&
        this.canChat(peer, channel);
    });
    this.broadcast(recipients, "message.mentioned", { channelId: channel.id, messageId: message.id, senderId: message.senderId,
      senderName, text: message.text.slice(0, replyPreviewLength) });
  }
  private reactToMessage(peer: Peer, { channelId, messageId, emoji, reacted }: { channelId: string; messageId: string; emoji: string; reacted: boolean }) {
    const channel = this.textChannel(peer, channelId);
    const accountId = peer.account!.id;
    this.messageRate.take(accountId);
    if (!this.config.messaging.persistence) fail("CONFLICT");
    const custom = customReaction.test(emoji);
    if (!custom && !isEmoji(emoji)) fail("INVALID_REQUEST");
    const total = this.db.transaction((tx) => {
      const message = tx.select({ id: messages.id }).from(messages).where(and(eq(messages.id, messageId),
        eq(messages.channelId, channel.id), gte(messages.createdAt, this.messageStorage.channelCutoff()))).get();
      if (!message) fail("NOT_FOUND");
      const forEmoji = and(eq(messageReactions.messageId, messageId), eq(messageReactions.emoji, emoji));
      const mine = tx.select({ emoji: messageReactions.emoji }).from(messageReactions)
        .where(and(forEmoji, eq(messageReactions.accountId, accountId))).get();
      if (Boolean(mine) === reacted) return undefined;
      if (reacted) {
        if (custom && this.customEmojis.get(emoji.slice("custom:".length))?.kind !== "emoji") fail("INVALID_REQUEST");
        const existing = tx.select({ emoji: messageReactions.emoji }).from(messageReactions).where(forEmoji).limit(1).get();
        if (!existing) {
          const { distinct } = tx.select({ distinct: sql<number>`count(distinct ${messageReactions.emoji})` }).from(messageReactions)
            .where(eq(messageReactions.messageId, messageId)).get()!;
          if (distinct >= maxReactionEmoji) {
            throw new ProtocolError("LIMIT", `A message can have at most ${maxReactionEmoji} different reactions.`);
          }
        }
        tx.insert(messageReactions).values({ messageId, emoji, accountId, createdAt: Date.now() }).run();
      } else {
        tx.delete(messageReactions).where(and(forEmoji, eq(messageReactions.accountId, accountId))).run();
      }
      return tx.select({ total: count() }).from(messageReactions).where(forEmoji).get()!.total;
    }, { behavior: "immediate" });
    if (total !== undefined) {
      this.broadcast(this.chatAudience(channel), "message.reactionsChanged", { channelId, messageId, emoji, count: total, accountId, reacted });
    }
    return {};
  }
  private sendMessage(peer: Peer, payload: { channelId: string; text: string; html?: string; replyTo?: string;
    mentions?: { accounts?: string[]; roles?: string[] }; stickerId?: string }, files: AttachmentData[] = []) {
    const { id: senderId, displayName: senderName } = peer.account!;
    this.messageRate.take(senderId);
    const channel = this.textChannel(peer, payload.channelId);
    const { stickerId } = payload;
    if (payload.text.length > this.config.messaging.max_length || (!stickerId && !files.length && !payload.text.trim())) fail("INVALID_REQUEST");
    if (stickerId && (files.length || payload.text.trim() || payload.html || payload.mentions?.accounts?.length ||
        payload.mentions?.roles?.length || this.customEmojis.get(stickerId)?.kind !== "sticker")) fail("INVALID_REQUEST");
    const replyTo = payload.replyTo ? this.replyTarget(channel, payload.replyTo) : undefined;
    const mentions = this.validMentions(payload.mentions);
    const message = { id: randomUUID(), channelId: channel.id, recipientId: null, senderId, createdAt: Date.now(), editedAt: null, text: stickerId ? "" : payload.text,
      html: payload.text.trim() && payload.html ? sanitizeChatHtml(payload.html) : null, pinnedAt: null, replyToId: replyTo?.id ?? null, stickerId: stickerId ?? null };
    const preview: ReplyPreview = { id: message.id, senderId, senderName, text: message.text.slice(0, replyPreviewLength), ...(stickerId ? { stickerId } : {}),
      ...(files[0] ? { attachmentName: files[0].name } : {}) };
    const fileBytes = files.reduce((total, { size }) => total + size, 0);
    if (this.config.messaging.persistence) {
      this.messageStorage.write((tx) => {
        if (files.length) {
          const used = attachmentUsage(tx, senderId);
          if (used.total + fileBytes > this.config.limits.stored_attachment_bytes) fail("LIMIT");
          if (used.account + fileBytes > this.config.limits.stored_attachment_bytes_per_account) fail("LIMIT");
        }
        tx.insert(messages).values(message).run();
        if (files.length) tx.insert(attachments).values(files.map((file, position) => ({ messageId: message.id, position, ...file }))).run();
        const mentionRows = this.mentionRows(message.id, mentions);
        if (mentionRows.length) tx.insert(messageMentions).values(mentionRows).run();
      });
    } else {
      const reference = { id: message.id, channelId: channel.id, senderId, recipientId: null, preview, stickerId };
      if (files.length) {
        const usedByAccount = this.liveAttachmentBytesByAccount.get(senderId) ?? 0;
        if (this.liveAttachmentBytes + fileBytes > Math.max(liveAttachmentLimit, this.maxAttachmentBytes * 4) ||
            usedByAccount + fileBytes > Math.max(liveAttachmentLimitPerAccount, this.maxAttachmentBytes)) {
          fail("LIMIT");
        }
        this.liveAttachments.set(message.id, { message: reference, files, size: fileBytes, expiresAt: message.createdAt + liveMessageLifetime });
        this.liveAttachmentBytes += fileBytes;
        this.liveAttachmentBytesByAccount.set(senderId, usedByAccount + fileBytes);
      } else this.liveText.add(reference);
    }
    const event = this.messagePayload(message, senderName, files.map(({ name, size }) => ({ name, size })), { replyTo, mentions });
    this.broadcast(this.chatAudience(channel), "message.created", event);
    this.notifyMentions(channel, message, senderName, mentions);
    return { messageId: message.id };
  }

  private attachmentPeer(session: Session, connectionId: string) {
    const peer = this.peer(connectionId);
    if (peer.session?.id !== session.id) fail("FORBIDDEN");
    this.verify(peer);
    return peer;
  }

  uploadAttachment(session: Session, payload: typeof httpBodies.attachmentUpload.static) {
    const peer = this.attachmentPeer(session, payload.connectionId);
    const channel = this.textChannel(peer, payload.channelId);
    this.require(peer.account!, "attachFiles", channel);
    const maxBytes = this.maxAttachmentBytes;
    const { files, ...message } = payload;
    if (files.some(({ data }) => data.length > attachmentDataLength(maxBytes))) this.attachmentTooLarge();
    return this.sendMessage(peer, message, files.map(({ name, data: encoded }) => {
      const data = Buffer.from(encoded, "base64");
      if (data.length > maxBytes) this.attachmentTooLarge();
      if (!data.length || data.toString("base64") !== encoded || !name.trim()) fail("INVALID_REQUEST");
      return { name, size: data.length, data };
    }));
  }

  private sendDirect(actor: Account, payload: Extract<Request, { type: "direct.send" }>["payload"], files: EncryptedFile[] = []) {
    const { accountId, id } = payload;
    this.require(actor, "sendDirectMessages");
    if (files.length) this.require(actor, "attachFiles");
    this.messageRate.take(actor.id);
    this.directMessages.peer(actor.id, accountId);
    if (isBanned(this.db, accountId)) fail("NOT_FOUND");
    const recipients = this.activeDevices(accountId);
    const message = this.directMessages.send(actor.id, payload, recipients.length > 0, files);
    if (message) this.broadcast([...this.activeDevices(actor.id), ...recipients], "direct.created", message);
    return { messageId: id, queued: !recipients.length };
  }

  /** Sends a direct message packet with files the sender encrypted. Each file may exceed the plaintext limit by the encryption overhead. */
  uploadDirectAttachment(session: Session, payload: typeof httpBodies.directAttachmentUpload.static) {
    const peer = this.attachmentPeer(session, payload.connectionId);
    const maxBytes = this.maxAttachmentBytes + directAttachmentOverhead;
    const { files, connectionId: _, ...packet } = payload;
    if (files.some(({ data }) => data.length > attachmentDataLength(maxBytes))) this.attachmentTooLarge();
    return this.sendDirect(peer.account!, packet, files.map(({ data: encoded }) => {
      const data = Buffer.from(encoded, "base64");
      if (data.length > maxBytes) this.attachmentTooLarge();
      if (data.length <= directAttachmentOverhead || data.toString("base64") !== encoded) fail("INVALID_REQUEST");
      return { size: data.length, data };
    }));
  }

  /** An encrypted direct message file, for the sender or recipient. */
  downloadDirectAttachment(session: Session, connectionId: string, messageId: string, index = 0) {
    this.attachmentPeer(session, connectionId);
    const size = this.directMessages.attachmentSize(session.accountId, messageId, index);
    this.attachmentDownloadRate.take(session.accountId, size);
    return { data: this.directMessages.attachmentData(messageId, index).toString("base64") };
  }

  attachmentTooLarge(): never {
    throw new ProtocolError("LIMIT", `Attachments are limited to ${this.maxAttachmentMiB} MiB per file.`);
  }

  downloadAttachment(session: Session, connectionId: string, messageId: string, index = 0) {
    const peer = this.attachmentPeer(session, connectionId);
    const readable = (channelId: string | null) => {
      const channel = channelId ? this.catalog.get(channelId) : undefined;
      return !!channel && this.canChat(peer, channel);
    };
    const live = this.liveAttachment(messageId);
    if (live && readable(live.message.channelId)) {
      const file = live.files[index];
      if (!file) fail("NOT_FOUND");
      this.attachmentDownloadRate.take(session.accountId, file.size);
      return { data: file.data.toString("base64") };
    }
    if (!this.config.messaging.persistence) fail("NOT_FOUND");
    const stored = this.db.select({ size: attachments.size, channelId: messages.channelId }).from(attachments)
      .innerJoin(messages, eq(messages.id, attachments.messageId))
      .where(and(eq(messages.id, messageId), eq(attachments.position, index), gte(messages.createdAt, this.messageStorage.channelCutoff())))
      .get();
    if (!stored || !readable(stored.channelId)) fail("NOT_FOUND");
    this.attachmentDownloadRate.take(session.accountId, stored.size);
    const { data } = this.db.select({ data: attachments.data }).from(attachments)
      .where(and(eq(attachments.messageId, messageId), eq(attachments.position, index))).get()!;
    return { data: data.toString("base64") };
  }

  uploadCustomEmoji(session: Session, body: typeof httpBodies.customEmojiUpload.static) {
    const actor = this.authorize(session.accountId, "manageEmojis");
    const emoji = this.db.transaction((tx) => {
      const created = this.customEmojis.create(actor.id, body);
      audit(tx, actor.id, "emoji.created", created.id, { kind: created.kind, name: created.name });
      return created;
    }, { behavior: "immediate" });
    this.broadcastAll("emoji.updated", emoji);
    return emoji;
  }

  /** Every emoji and sticker, for clients whose snapshot left the catalog out. */
  customEmojiCatalog() {
    return this.customEmojis.list();
  }

  customEmojiImage(id: string) {
    return this.customEmojis.image(id);
  }

  private deleteCustomEmoji(actorId: string, id: string) {
    this.db.transaction((tx) => {
      const removed = this.customEmojis.remove(id);
      audit(tx, actorId, "emoji.deleted", id, { kind: removed.kind, name: removed.name });
    }, { behavior: "immediate" });
    this.broadcastAll("emoji.deleted", { id });
  }

  private removeLiveAttachment(id: string) {
    const entry = this.liveAttachments.get(id);
    if (!entry) return;
    this.liveAttachmentBytes -= entry.size;
    const { senderId } = entry.message;
    const remaining = this.liveAttachmentBytesByAccount.get(senderId)! - entry.size;
    if (remaining) this.liveAttachmentBytesByAccount.set(senderId, remaining);
    else this.liveAttachmentBytesByAccount.delete(senderId);
    this.liveAttachments.delete(id);
  }

  private liveAttachment(id: string) {
    const entry = this.liveAttachments.get(id);
    if (entry && entry.expiresAt > Date.now()) return entry;
  }

  private async dispatch(peer: Peer, request: Request) {
    if (request.type === "connection.authenticate") {
      if (peer.account || peer.deadline <= Date.now()) fail("AUTH_FAILED");
      if (!request.payload.versions.includes(version)) fail("VERSION_UNSUPPORTED");
      const session = this.auth.consumeTicket(request.payload.ticket);
      if ((this.kicked.get(session.accountId) ?? 0) > Date.now()) {
        throw new ProtocolError("FORBIDDEN", "You were kicked from this server. Try again in a minute.");
      }
      const group = this.online.get(session.accountId) ?? new Set<Peer>();
      if (group.size >= this.config.limits.connections_per_account || !group.size && this.online.size >= this.config.server.max_users) fail("LIMIT");
      peer.session = session;
      peer.account = this.auth.account(session.accountId);
      peer.connectedAt = performance.now();
      peer.adminMuted = !!this.db.select({ accountId: speakingRestrictions.accountId }).from(speakingRestrictions)
        .where(eq(speakingRestrictions.accountId, session.accountId)).get();
      peer.adminDeafened = !!this.db.select({ accountId: hearingRestrictions.accountId }).from(hearingRestrictions)
        .where(eq(hearingRestrictions.accountId, session.accountId)).get();
      this.releasePending(peer.source);
      group.add(peer);
      this.online.set(session.accountId, group);
      this.connected.set(peer.id, peer);
      this.probeConnection(peer);
      audit(this.db, session.accountId, "connection.opened", null, { connectionId: peer.id });
      this.presenceAccount(session.accountId, peer);
      return this.snapshot(peer);
    }
    const actor = this.verify(peer);
    if (activeRequests.has(request.type)) peer.lastActiveAt = Date.now();
    if (request.type.startsWith("media.")) {
      this.mediaRate.take(actor.id);
      if (request.type === "media.ice.restart") this.iceRate.take(actor.id);
      let whisper: WhisperRoute | undefined;
      if (request.type === "media.transport.create") {
        const { whisperChannelId, whisperPassword, kind, direction } = request.payload;
        if (whisperPassword !== undefined && !whisperChannelId) fail("INVALID_REQUEST");
        if (whisperChannelId) {
          if (kind || direction !== "send") fail("INVALID_REQUEST");
          const channel = this.catalog.get(whisperChannelId);
          if (!channel) fail("FORBIDDEN");
          whisper = { channelId: channel.id, passwordHash: channel.passwordHash };
          if (!this.canWhisper(peer, whisper)) fail("FORBIDDEN");
          const { passwordHash } = whisper;
          if (passwordHash && (!whisperPassword || !await this.password(actor.id, () => Bun.password.verify(whisperPassword, passwordHash)))) {
            fail("FORBIDDEN");
          }
        }
      }
      return this.media.handle(peer, request as Extract<Request, { type: `media.${string}` }>, (send, receive) => {
        const current = this.verify(peer);
        const channel = this.channelMember(peer);
        if (!this.canJoin(peer, channel)) fail("FORBIDDEN");
        if (send) {
          if (!this.canSpeak(peer, channel)) fail("FORBIDDEN");
          if (send !== "audio") this.require(current, videoPermissions[send], channel);
          if ((send === "audio" && peer.muted) || peer.adminMuted || peer.placementMuted || peer.deafened || peer.adminDeafened || peer.afk) fail("FORBIDDEN");
        }
        if (receive && (peer.deafened || peer.adminDeafened || peer.afk)) fail("FORBIDDEN");
      }, (route) => this.canWhisper(peer, route), whisper);
    }
    switch (request.type) {
      case "connection.renew": {
        const session = this.auth.consumeTicket(request.payload.ticket);
        if (session.id !== peer.session!.id) fail("AUTH_FAILED");
        peer.session = session;
        return { expiresAt: session.expiresAt };
      }
      case "heartbeat": return { time: Date.now(), sessionExpiresAt: peer.session!.expiresAt };
      case "state.get": return this.snapshot(peer);
      case "channel.create":
      case "channel.edit": return this.changeChannel(peer, request.payload);
      case "channel.delete": {
        const channel = this.channel(request.payload.channelId);
        this.require(actor, "removeChannels", channel);
        if (channel.id === LOBBY || [...this.catalog.values()].some(({ parentId }) => parentId === channel.id)) fail("CONFLICT");
        this.removeChannel(channel.id, actor.id);
        break;
      }
      case "channel.join": {
        this.joinRate.take(actor.id);
        const { channelId, password } = request.payload;
        const channel = this.channel(channelId);
        this.require(actor, "join", channel);
        if (channel.passwordHash && peer.channelId !== channelId &&
            (!password || !await this.password(actor.id, () => Bun.password.verify(password, channel.passwordHash!)))) {
          throw new ProtocolError("FORBIDDEN", "Incorrect channel password.");
        }
        const current = this.verify(peer);
        if (this.channel(channelId) !== channel) fail("CONFLICT");
        this.require(current, "join", channel);
        this.join(peer, channel);
        return this.snapshot(peer);
      }
      case "channel.leave": this.leave(peer); return this.snapshot(peer);
      case "channel.view": this.view(peer, request.payload.channelId); break;
      case "channel.move": {
        const { payload } = request;
        const ids = "connectionIds" in payload ? new Set(payload.connectionIds) : [payload.connectionId];
        const targets = Array.from(ids, (id) => this.peer(id));
        const channel = this.channel(payload.channelId);
        this.require(actor, "move", channel);
        for (const target of targets) {
          if (target.channelId) this.require(actor, "move", this.channelMember(target));
          this.subordinate(actor, target.account!);
        }
        this.requireChannelCapacity(channel, targets.filter((target) => target.channelId !== channel.id).length);
        for (const target of targets) {
          if (target.channelId !== channel.id) {
            this.join(target, channel);
            if (!this.allowed(target.account!, "join", channel) || !this.allowed(target.account!, "speak", channel)) {
              target.placedChannelId = channel.id;
              target.placementMuted = true;
              this.media.stopSending(target.id);
              this.memberChanged(target);
            }
            audit(this.db, actor.id, "channel.moved", target.account!.id, { channelId: channel.id, channelName: channel.name });
          }
          this.event(target, "channel.changed", { channelId: channel.id });
        }
        break;
      }
      case "presence.set": {
        const { muted, deafened, afk, afkMessage } = request.payload;
        peer.muted = muted ?? peer.muted;
        peer.deafened = deafened ?? peer.deafened;
        peer.afk = afk ?? peer.afk;
        if (afkMessage !== undefined) peer.afkMessage = afkMessage.trim();
        return this.applyPresence(peer);
      }
      case "moderation.afk": {
        const target = this.peer(request.payload.connectionId);
        const channel = this.channelMember(target);
        this.require(actor, "mute");
        this.require(actor, "mute", channel);
        this.subordinate(actor, target.account!);
        if (!target.afk) {
          audit(this.db, actor.id, "account.marked_afk", target.account!.id, { connectionId: target.id });
          this.markAfk(target);
        }
        break;
      }
      case "role.add": return this.addRole(actor, request.payload.accountId, request.payload.role);
      case "role.remove": return this.removeRole(actor, request.payload.accountId, request.payload.role);
      case "channel.override": {
        const { channelId, ...change } = request.payload;
        this.overrideChannel(actor, this.channel(channelId), change);
        this.recheckAll();
        break;
      }
      case "moderation.mute":
      case "moderation.deafen": {
        const target = this.peer(request.payload.connectionId);
        const channel = this.channelMember(target);
        this.require(actor, "mute");
        this.require(actor, "mute", channel);
        this.subordinate(actor, target.account!);
        const accountId = target.account!.id;
        const deafen = request.type === "moderation.deafen";
        const table = deafen ? hearingRestrictions : speakingRestrictions;
        const restricted = request.type === "moderation.deafen" ? request.payload.deafened : request.payload.muted;
        const action = deafen ? (restricted ? "account.deafened" : "account.undeafened")
          : (restricted ? "account.muted" : "account.unmuted");
        this.db.transaction((tx) => {
          const existing = tx.select({ actorId: table.actorId }).from(table).where(eq(table.accountId, accountId)).get();
          if (existing && !actor.roles.includes(roleIds.Owner) &&
              this.effectiveRank(actor) < this.effectiveRank(this.auth.account(existing.actorId))) fail("FORBIDDEN");
          if (restricted) tx.insert(table).values({ accountId, actorId: actor.id })
            .onConflictDoUpdate({ target: table.accountId, set: { actorId: actor.id } }).run();
          else tx.delete(table).where(eq(table.accountId, accountId)).run();
          audit(tx, actor.id, action, accountId);
        }, { behavior: "immediate" });
        for (const connection of [...(this.online.get(accountId) ?? [])]) {
          if (deafen) connection.adminDeafened = restricted;
          else {
            connection.adminMuted = restricted;
            if (!restricted) connection.placementMuted = false;
          }
          if (restricted) {
            this.media.stopSending(connection.id);
            if (deafen) this.media.stopReceiving(connection.id);
          }
          this.memberChanged(connection);
        }
        break;
      }
      case "moderation.kick":
      case "moderation.ban":
      case "moderation.unban": {
        const { accountId } = request.payload;
        this.require(actor, request.type === "moderation.kick" ? "kick" : "ban");
        const target = this.auth.account(accountId);
        if (request.type === "moderation.kick") this.subordinate(actor, target);
        else if (!this.canBan(actor, target)) fail("FORBIDDEN");
        if (request.type === "moderation.ban") {
          const seconds = request.payload.expiresInSeconds;
          this.auth.ban(actor.id, accountId, seconds ? Date.now() + seconds * 1000 : null);
        } else {
          this.db.transaction((tx) => {
            if (request.type === "moderation.unban") tx.delete(bans).where(eq(bans.accountId, accountId)).run();
            audit(tx, actor.id, request.type, accountId);
          }, { behavior: "immediate" });
          if (request.type === "moderation.kick") {
            // A short cooldown stops the client from reconnecting straight away.
            this.kicked.set(accountId, Date.now() + kickSeconds * 1000);
            for (const target of [...(this.online.get(accountId) ?? [])]) this.disconnect(target, 4403, "Kicked");
          }
        }
        break;
      }
      case "invitation.create": {
        this.require(actor, "manageInvitations");
        const { expiresInSeconds, uses, expiresAt } = request.payload;
        return this.auth.invitation(actor, expiresInSeconds, uses, expiresAt);
      }
      case "invitation.list": this.require(actor, "manageInvitations"); return this.auth.invitations(actor);
      case "invitation.analytics": this.require(actor, "manageInvitations"); return this.auth.invitationAnalytics(actor);
      case "invitation.update": {
        this.require(actor, "manageInvitations");
        const { invitationId, ...changes } = request.payload;
        return this.auth.updateInvitation(actor, invitationId, changes);
      }
      case "invitation.revoke": this.require(actor, "manageInvitations"); this.auth.revokeInvitation(actor, request.payload.invitationId); break;
      case "admin.diagnostics": {
        this.require(actor, "viewAdmin");
        const stats = await this.media.diagnostics();
        this.require(this.verify(peer), "viewAdmin");
        return { users: this.online.size, connections: this.connected.size, activeChannels: this.memberships.size,
          memory: process.memoryUsage(), cpu: process.cpuUsage(), ...stats };
      }
      case "admin.audit":
        this.require(actor, "viewAdmin");
        return this.db.select({ id: auditEvents.id, actorId: auditEvents.actorId, action: auditEvents.action,
          targetId: auditEvents.targetId, createdAt: auditEvents.createdAt }).from(auditEvents)
          .where(request.payload.before ? lt(auditEvents.id, request.payload.before) : undefined)
          .orderBy(desc(auditEvents.id)).limit(100).all();
      case "server.settings": {
        this.require(actor, "manageSettings");
        const trimmed = request.payload.name?.trim();
        if (trimmed !== undefined && process.env.VOICE_SERVER_NAME !== undefined) fail("FORBIDDEN");
        this.db.transaction((tx) => {
          if (trimmed !== undefined) {
            tx.insert(settings).values({ key: "name", value: trimmed })
              .onConflictDoUpdate({ target: settings.key, set: { value: trimmed } }).run();
          }
          audit(tx, actor.id, "server.settings_changed", null);
        }, { behavior: "immediate" });
        if (trimmed !== undefined) this.config.server.name = trimmed;
        this.broadcastAll("server.changed", { name: this.config.server.name, registration: this.config.server.registration });
        break;
      }
      case "message.send": return this.sendMessage(peer, request.payload);
      case "message.history": return this.history(peer, request.payload);
      case "message.context": return this.messageContext(peer, request.payload);
      case "message.pins": return this.pinnedMessages(peer, request.payload);
      case "emoji.list": return this.customEmojis.page(request.payload.after, customEmojiPage);
      case "emoji.rename": {
        this.require(actor, "manageEmojis");
        const { id, name } = request.payload;
        const emoji = this.db.transaction((tx) => {
          const previous = this.customEmojis.get(id) ?? fail("NOT_FOUND");
          const renamed = this.customEmojis.rename(id, name);
          audit(tx, actor.id, "emoji.renamed", id, { kind: renamed.kind, name: renamed.name, previousName: previous.name });
          return renamed;
        }, { behavior: "immediate" });
        this.broadcastAll("emoji.updated", emoji);
        return emoji;
      }
      case "emoji.delete": {
        this.require(actor, "manageEmojis");
        this.deleteCustomEmoji(actor.id, request.payload.id);
        break;
      }
      case "message.react": return this.reactToMessage(peer, request.payload);
      case "message.search": return this.searchMessages(peer, request.payload);
      case "message.pin": return this.setMessagePin(peer, request.payload);
      case "direct.peer": return this.directMessages.identities(actor.id, request.payload.accountId);
      case "direct.inbox": return this.directMessages.inbox(actor.id);
      case "direct.history": return this.directMessages.history(actor.id, request.payload.accountId, request.payload.before);
      case "direct.send": return this.sendDirect(actor, request.payload);
      case "direct.edit": {
        const { accountId } = request.payload;
        this.require(actor, "sendDirectMessages");
        this.messageRate.take(actor.id);
        const recipients = this.activeDevices(accountId);
        const message = this.directMessages.edit(actor.id, request.payload, recipients.length > 0);
        this.broadcast([...this.activeDevices(actor.id), ...recipients], "direct.edited", message);
        return {};
      }
      case "direct.delete": {
        const { accountId, id } = request.payload;
        this.require(actor, "sendDirectMessages");
        this.messageRate.take(actor.id);
        const recipients = this.activeDevices(accountId);
        this.directMessages.delete(actor.id, accountId, id, recipients.length > 0);
        this.broadcast([...this.activeDevices(actor.id), ...recipients], "direct.deleted", { id, senderId: actor.id, recipientId: accountId });
        return {};
      }
      case "direct.pending": return this.directMessages.pending(actor.id);
      case "direct.ack": {
        this.directMessages.acknowledge(actor.id, request.payload.ids);
        break;
      }
      case "chat.typing": {
        this.typingRate.take(actor.id);
        const payload = request.payload;
        if ("channelId" in payload) {
          const channel = this.channel(payload.channelId);
          if (!this.canChat(peer, channel)) fail("FORBIDDEN");
          this.broadcast(this.chatAudience(channel).filter((reader) => reader.account?.id !== actor.id), "chat.typing",
            { channelId: channel.id, accountId: actor.id, displayName: actor.displayName });
          return {};
        }
        this.require(actor, "sendDirectMessages");
        if (actor.id === payload.accountId) fail("INVALID_REQUEST");
        if (!isBanned(this.db, payload.accountId)) {
          this.broadcast(this.activeDevices(payload.accountId), "chat.typing", { accountId: actor.id, displayName: actor.displayName });
        }
        return {};
      }
      case "direct.poke": {
        const { accountId, message } = request.payload;
        this.require(actor, "sendDirectMessages");
        if (actor.id === accountId) fail("INVALID_REQUEST");
        const recipients = this.activeDevices(accountId);
        if (!recipients.length || isBanned(this.db, accountId)) {
          throw new ProtocolError("CONFLICT", "The recipient is offline.");
        }
        // An undeliverable poke does not spend the sender's allowance.
        try {
          this.pokeRate.take(actor.id);
        } catch (error) {
          if (!(error instanceof ProtocolError) || error.code !== "RATE_LIMITED") throw error;
          // Clients read the wait from this message to hold off sending until it passes.
          const seconds = Math.max(1, Math.ceil(this.pokeRate.retryAfterMs(actor.id) / 1000));
          throw new ProtocolError("RATE_LIMITED", `You're poking too fast. Try again in ${seconds} ${seconds === 1 ? "second" : "seconds"}.`);
        }
        this.broadcast(recipients, "direct.poked", {
          id: randomUUID(), senderId: actor.id, senderName: actor.displayName, recipientId: accountId,
          message: message?.trim() || undefined,
        });
        return {};
      }
      case "message.edit": {
        const { messageId, text, html } = request.payload;
        this.messageRate.take(actor.id);
        const mentions = request.payload.mentions && this.validMentions(request.payload.mentions);
        const attachment = this.liveAttachment(messageId);
        const live = attachment?.message ?? this.liveText.get(messageId);
        const stored = this.config.messaging.persistence
          ? this.db.select().from(messages).where(eq(messages.id, messageId)).get()
          : undefined;
        const message = live ?? stored ?? fail("NOT_FOUND");
        if (!message.channelId || message.senderId !== actor.id) fail("NOT_FOUND");
        const channel = this.textChannel(peer, message.channelId);
        if (message.stickerId) fail("INVALID_REQUEST");
        const hasFile = Boolean(attachment) || Boolean(stored &&
          this.db.select({ id: attachments.messageId }).from(attachments).where(eq(attachments.messageId, messageId)).get());
        if (text.length > this.config.messaging.max_length || (!hasFile && !text.trim())) fail("INVALID_REQUEST");
        const edited = { text, html: text.trim() && html ? sanitizeChatHtml(html) : null, editedAt: Date.now() };
        if (stored) {
          this.messageStorage.write((tx) => {
            tx.update(messages).set(edited).where(eq(messages.id, messageId)).run();
            if (!mentions) return;
            tx.delete(messageMentions).where(eq(messageMentions.messageId, messageId)).run();
            const mentionRows = this.mentionRows(messageId, mentions);
            if (mentionRows.length) tx.insert(messageMentions).values(mentionRows).run();
          });
        }
        if (live?.preview) live.preview = { ...live.preview, text: text.slice(0, replyPreviewLength) };
        this.broadcast(this.chatAudience(channel),
          "message.edited", { messageId, ...(stored ? { channelId: channel.id } : {}), text: edited.text, html: edited.html ?? undefined, editedAt: edited.editedAt,
            ...(mentions ? { mentions } : {}) });
        break;
      }
      case "message.delete": {
        const { messageId } = request.payload;
        const attachment = this.liveAttachment(messageId);
        const live = attachment?.message ?? this.liveText.get(messageId);
        const message = live ?? this.db.select().from(messages).where(eq(messages.id, messageId)).get() ?? fail("NOT_FOUND");
        if (message.channelId) {
          const channel = this.channel(message.channelId);
          if (!this.canJoin(peer, channel) || (peer.channelId !== channel.id && !this.canChat(peer, channel))) fail("NOT_FOUND");
          if (message.senderId !== actor.id) this.require(actor, "deleteChannels", channel);
        } else if (message.senderId !== actor.id) fail("NOT_FOUND");
        this.db.transaction((tx) => {
          if (!live) tx.delete(messages).where(eq(messages.id, message.id)).run();
          audit(tx, actor.id, "message.deleted", message.id);
        }, { behavior: "immediate" });
        if (attachment) this.removeLiveAttachment(message.id);
        else this.liveText.delete(message.id);
        const event = { messageId: message.id, ...(!live && message.channelId ? { channelId: message.channelId } : {}) };
        if (message.channelId) {
          const channel = this.channel(message.channelId);
          this.broadcast(new Set([...(this.memberships.get(channel.id) ?? []), ...this.chatAudience(channel)]), "message.deleted", event);
        }
        else {
          const recipients = new Set([...(this.online.get(message.senderId) ?? []), ...(this.online.get(message.recipientId!) ?? [])]);
          this.broadcast(recipients, "message.deleted", event);
        }
        break;
      }
      default: fail("INVALID_REQUEST");
    }
    return {};
  }
}
