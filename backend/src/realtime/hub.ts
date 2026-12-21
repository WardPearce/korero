import { and, eq } from "drizzle-orm";
import type { Config } from "../config";
import { audit, roleIds, type Permission, type Store } from "../database";
import { channelPasswordEntries, channels } from "../database/schema";
import { isBanned, type Account, type Auth, type Session } from "../modules/auth";
import { CustomEmojis } from "../modules/custom-emojis";
import { DirectMessages } from "../modules/direct-messages";
import { LiveMessageIndex } from "../modules/live-message-index";
import type { Media, WhisperRoute } from "../modules/media";
import { MessageSearch } from "../modules/message-search";
import { MessageStorage } from "../modules/message-storage";
import { fail, RateLimit } from "../security/errors";
import { PasswordWork } from "../security/work";
import { ChannelCatalog } from "./catalog";
import { Connections } from "./connections";
import { videoPermissions } from "./constants";
import { LiveAttachments } from "./live-attachments";
import { Permissions } from "./permissions";
import { ServerSettings } from "./settings";
import type { Channel, MessageReference, Peer } from "./types";

/** Services that follow connections in and out of voice channels and react to access changes. */
export interface HubObserver {
  voiceJoined?(peer: Peer, channel: Channel): void;
  voiceLeft?(peer: Peer, channelId: string): void;
  /** The connection closed; `code` is the close code the server sent, such as 4403 for a kick. */
  disconnected?(peer: Peer, code?: number): void;
  channelRemoved?(channelId: string): void;
  /** Roles, grants or channel overrides changed, so access must be checked again. */
  accessChanged?(): void;
  /** Fields this service adds to a connection's snapshot. */
  snapshot?(peer: Peer): Record<string, unknown>;
  /** Fields this service adds to a channel's snapshot entry. */
  channelSnapshot?(peer: Peer, channel: Channel): Record<string, unknown>;
}

/**
 * The state every realtime service shares, and the core operations on it: who is connected, which voice
 * channel each connection is in, which chats it reads, and what it may see there.
 */
export class Hub {
  readonly catalog = new ChannelCatalog();
  readonly permissions: Permissions;
  readonly settings: ServerSettings;
  readonly connections: Connections;
  readonly messageStorage: MessageStorage;
  readonly messageSearch: MessageSearch;
  readonly customEmojis: CustomEmojis;
  readonly directMessages: DirectMessages;
  /** Text messages kept in memory when channel history is not stored. */
  readonly liveText = new LiveMessageIndex<MessageReference>();
  readonly liveAttachments = new LiveAttachments();
  /** Shared by channel and direct messages. */
  readonly messageRate: RateLimit;
  /** Bytes of attachments downloaded per account, shared by channel and direct messages. */
  readonly attachmentDownloadRate: RateLimit;
  /** Increases whenever any account's roles change, so role managers can refresh their account listings. */
  accountsRevision = 0;
  readonly observers: HubObserver[] = [];
  private readonly passwordWork = new PasswordWork();

  constructor(readonly db: Store, readonly auth: Auth, readonly media: Media, readonly config: Config) {
    this.messageStorage = new MessageStorage(db, config.messaging);
    this.customEmojis = new CustomEmojis(db, config.limits);
    this.messageSearch = new MessageSearch(config);
    this.directMessages = new DirectMessages(db, config, this.messageStorage);
    this.settings = new ServerSettings(db, config);
    db.delete(channels).where(eq(channels.temporary, true)).run();
    for (const channel of db.select().from(channels).all()) this.catalog.set(channel.id, channel);
    this.permissions = new Permissions(db, this.catalog);
    this.messageRate = new RateLimit(config.messaging.per_minute);
    this.attachmentDownloadRate = new RateLimit(config.limits.attachment_download_bytes_per_minute);
    this.connections = new Connections(config.limits, (peer) => {
      this.disconnect(peer);
      peer.socket.terminate();
    });
  }

  /** Loads the account and requires the permission server-wide. */
  authorize(accountId: string, permission: Permission) {
    const account = this.auth.account(accountId);
    this.permissions.require(account, permission);
    return account;
  }

  /** Runs password hashing or checks one at a time per account. */
  password<T>(accountId: string, run: () => Promise<T>) {
    return this.passwordWork.run(accountId, run);
  }

  /** Confirms the connection's session is still valid and its account not banned, and returns the account. */
  verify(peer: Peer) {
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

  disconnect(peer: Peer, code?: number, reason?: string) {
    if (peer.closed) return;
    peer.closed = true;
    if (peer.account) {
      const { connected, online } = this.connections;
      connected.delete(peer.id);
      const group = online.get(peer.account.id)!;
      group.delete(peer);
      if (!group.size) online.delete(peer.account.id);
      this.leave(peer);
      this.unview(peer);
      for (const observer of this.observers) observer.disconnected?.(peer, code);
      audit(this.db, peer.account.id, "connection.closed", null, { connectionId: peer.id });
      if (!group.size) this.connections.broadcastAll("presence.offline", { accountId: peer.account.id });
      else this.presenceAccount(peer.account.id);
    } else this.connections.release(peer.source);
    if (code) peer.socket.close(code, reason);
  }

  /** HTTP requests act through one of the caller's own WebSocket connections. */
  sessionPeer(session: Session, connectionId: string) {
    const peer = this.connections.find(connectionId);
    if (peer.session?.id !== session.id) fail("FORBIDDEN");
    this.verify(peer);
    return peer;
  }

  /** The open connections belonging to an authenticated HTTP session. */
  sessionPeers(session: Session) {
    return this.connections.ofAccount(session.accountId).filter((peer) => peer.session?.id === session.id);
  }

  /** An account's connections whose sessions are still valid. */
  activeDevices(accountId: string) {
    return this.connections.ofAccount(accountId).filter(({ session }) => session && this.auth.getSession(session.id));
  }

  // How a connection appears to others

  member(peer: Peer) {
    const { id, displayName, role, roles, badge } = peer.account!;
    const e2ee = peer.channelId ? this.catalog.get(peer.channelId)?.e2ee : false;
    return { connectionId: peer.id, accountId: id, displayName, role, roles, badge, ...e2ee && peer.identityKey ? { publicKey: peer.identityKey } : {},
      afk: peer.afk, afkMessage: peer.afk ? peer.afkMessage : "",
      muted: peer.muted || peer.deafened || peer.afk, deafened: peer.deafened || peer.afk, adminMuted: peer.adminMuted || peer.placementMuted,
      adminDeafened: peer.adminDeafened, canTalk: this.talkState(peer),
      talkGranted: peer.talkGrant ? { expiresAt: peer.talkGrant.expiresAt } : null, talkRequest: peer.talkRequest };
  }

  private talkState(peer: Peer) {
    const channel = peer.channelId ? this.catalog.get(peer.channelId) : undefined;
    return !channel || this.hasTalkPower(peer, channel);
  }

  /** A member as listed in the channel tree. Only viewers in the same channel learn whether they are speaking. */
  treeMember(peer: Peer, channelId: string, viewer: Peer) {
    return viewer.channelId === channelId
      ? { ...this.member(peer), speaking: this.media.isSpeaking(channelId, peer.id) } : this.member(peer);
  }

  memberChanged(peer: Peer) {
    if (!peer.channelId) return;
    const channelId = peer.channelId;
    this.connections.broadcast(this.connections.memberships.get(channelId), "channel.userChanged", { channelId, ...this.member(peer) });
    this.broadcastVisible(channelId, "channel.member", { channelId, ...this.member(peer) });
  }

  /** Sends to every account that can see the channel in its tree. */
  broadcastVisible(channelId: string, type: string, payload: unknown, except?: ReadonlySet<string>) {
    const channel = this.catalog.get(channelId);
    if (!channel) return;
    for (const peers of this.connections.online.values()) {
      if ([...peers].some((peer) => this.canJoin(peer, channel))) {
        this.connections.broadcast(except ? [...peers].filter(({ id }) => !except.has(id)) : peers, type, payload);
      }
    }
  }

  presenceAccount(accountId: string, except?: Peer) {
    const members = this.connections.online.get(accountId);
    if (!members?.size) return;
    const { id, displayName, avatarId, roles, badge } = members.values().next().value!.account!;
    this.connections.broadcastAll("presence.changed", { accountId: id, displayName, avatarId, roles, badge, connections: members.size }, except);
  }

  /** Reloads an account after its name, roles or badge change, and rechecks what its connections may do. */
  accountChanged(id: string) {
    const peers = this.connections.online.get(id);
    if (!peers?.size) return;
    const account = this.auth.account(id);
    for (const peer of [...peers]) {
      peer.account = account;
      this.recheck(peer);
      this.memberChanged(peer);
    }
    for (const observer of this.observers) observer.accessChanged?.();
    this.presenceAccount(id);
    this.connections.broadcast(peers, "state.invalidated", {});
  }

  /** Stops the media a connection's mute, deafen and AFK state no longer allows, and tells the channel. */
  applyPresence(peer: Peer) {
    const member = this.member(peer);
    if (member.deafened) this.media.stopSending(peer.id);
    else if (member.muted) this.media.stopSending(peer.id, "audio");
    if (member.deafened) this.media.stopReceiving(peer.id);
    this.memberChanged(peer);
    return member;
  }

  /** Sets AFK on someone else's behalf. They clear it themselves with `presence.set`. */
  markAfk(peer: Peer) {
    peer.afk = true;
    peer.afkMessage = "";
    this.applyPresence(peer);
  }

  // Access

  private placed(peer: Peer, channel: Channel) {
    return peer.channelId === channel.id && peer.placedChannelId === channel.id;
  }

  /** Records that an account entered a channel's current password, so it need not enter it again. */
  recordChannelPassword(accountId: string, channel: Channel) {
    if (!channel.passwordHash) return;
    const passwordHash = channel.passwordHash;
    this.db.insert(channelPasswordEntries).values({ accountId, channelId: channel.id, passwordHash })
      .onConflictDoUpdate({ target: [channelPasswordEntries.accountId, channelPasswordEntries.channelId], set: { passwordHash } }).run();
  }

  /** The password hash each channel had when the account last entered its password, by channel ID. */
  channelPasswordEntries(accountId: string) {
    const rows = this.db.select({ channelId: channelPasswordEntries.channelId, passwordHash: channelPasswordEntries.passwordHash })
      .from(channelPasswordEntries).where(eq(channelPasswordEntries.accountId, accountId)).all();
    return new Map(rows.map(({ channelId, passwordHash }) => [channelId, passwordHash]));
  }

  /** Whether the channel has no password, or the account entered its current one. Changing the password resets this. */
  hasUsedChannelPassword(accountId: string, channel: Channel) {
    if (!channel.passwordHash) return true;
    const row = this.db.select({ passwordHash: channelPasswordEntries.passwordHash }).from(channelPasswordEntries)
      .where(and(eq(channelPasswordEntries.accountId, accountId), eq(channelPasswordEntries.channelId, channel.id))).get();
    return row?.passwordHash === channel.passwordHash;
  }

  /**
   * Whether the account may enter the channel without typing its password: it has none, the account may bypass
   * channel passwords there, or the account already entered the current one.
   */
  mayEnterWithoutPassword(account: Account, channel: Channel) {
    return !channel.passwordHash || this.permissions.allowed(account, "bypassChannelPassword", channel) ||
      this.hasUsedChannelPassword(account.id, channel);
  }

  canJoin(peer: Peer, channel: Channel) {
    return this.placed(peer, channel) || this.permissions.allowed(peer.account!, "join", channel);
  }

  canSpeak(peer: Peer, channel: Channel) {
    return (this.placed(peer, channel) || this.permissions.allowed(peer.account!, "speak", channel)) && this.hasTalkPower(peer, channel);
  }

  /** Whether the account's talk power reaches the channel's bar. Only the channel's own grant stands in for it. */
  reachesTalkPower(account: Account, channel: Channel) {
    return account.roles.includes(roleIds.Owner) || this.permissions.accountTalkPower(account) >= channel.neededTalkPower;
  }

  hasTalkPower(peer: Peer, channel: Channel) {
    return peer.talkGrant?.channelId === channel.id || this.reachesTalkPower(peer.account!, channel);
  }

  /**
   * Members and outside readers share text access: anyone who may join and use text there,
   * except that a password-protected channel is only readable from inside it.
   */
  canChat(peer: Peer, channel: Channel) {
    const account = peer.account!;
    return this.canJoin(peer, channel) && this.permissions.allowed(account, "text", channel) &&
      (peer.channelId === channel.id || !channel.passwordHash);
  }

  canWhisper(peer: Peer, { channelId, passwordHash }: WhisperRoute) {
    const channel = this.catalog.get(channelId);
    const account = peer.account!;
    const permissions = this.permissions;
    return !!peer.channelId && !!channel && !channel.e2ee && channel.id !== peer.channelId && channel.passwordHash === passwordHash &&
      Boolean(this.connections.memberships.get(channelId)?.size) && permissions.allowed(account, "join", channel) &&
      permissions.allowed(account, "speak", channel) && this.reachesTalkPower(account, channel) && permissions.allowed(account, "whisper", channel) &&
      permissions.allowed(account, "whisper", this.catalog.find(peer.channelId));
  }

  /** The voice channel the connection is in, or `FORBIDDEN` when it is in none. */
  joinedChannel(peer: Peer) {
    return peer.channelId ? this.catalog.find(peer.channelId) : fail("FORBIDDEN");
  }

  /** A channel whose chat the connection may read and write, or `FORBIDDEN`. */
  textChannel(peer: Peer, channelId: string) {
    const channel = this.catalog.find(channelId);
    if (!this.canChat(peer, channel)) fail("FORBIDDEN");
    return channel;
  }

  /** Connections that receive a channel's chat events: its members and its outside readers. */
  chatAudience(channel: Channel) {
    const { memberships, viewers } = this.connections;
    const audience = new Set([...(memberships.get(channel.id) ?? []), ...(viewers.get(channel.id) ?? [])]);
    return [...audience].filter((peer) => this.canChat(peer, channel));
  }

  // Voice membership

  requireChannelCapacity(channel: Channel, incoming: number) {
    if (incoming && (this.connections.memberships.get(channel.id)?.size ?? 0) + incoming >
      Math.min(channel.capacity ?? Infinity, this.config.limits.users_per_channel)) fail("LIMIT");
  }

  join(peer: Peer, channel: Channel) {
    if (peer.channelId === channel.id) return;
    if (channel.e2ee && !peer.voiceE2ee) fail("E2EE_UNSUPPORTED");
    this.requireChannelCapacity(channel, 1);
    const members = this.connections.memberships.get(channel.id) ?? new Set<Peer>();
    this.leave(peer);
    if (peer.closed || !this.catalog.has(channel.id)) fail("CONFLICT");
    peer.channelId = channel.id;
    peer.canTalk = this.hasTalkPower(peer, channel);
    peer.membershipEpoch++;
    members.add(peer);
    this.connections.memberships.set(channel.id, members);
    audit(this.db, peer.account!.id, "voice.joined", channel.id, { channelName: channel.name });
    this.broadcastVisible(channel.id, "channel.member", { channelId: channel.id, ...this.member(peer) });
    this.connections.broadcast(members, "channel.userJoined", { channelId: channel.id, ...this.member(peer) }, peer);
    for (const observer of this.observers) observer.voiceJoined?.(peer, channel);
  }

  leave(peer: Peer) {
    const channelId = peer.channelId;
    if (!channelId) return;
    peer.channelId = null;
    peer.placedChannelId = null;
    peer.placementMuted = false;
    peer.talkGrant = null;
    peer.talkRequest = null;
    peer.canTalk = true;
    peer.membershipEpoch++;
    audit(this.db, peer.account!.id, "voice.left", channelId, { channelName: this.catalog.get(channelId)?.name ?? null });
    const members = this.connections.memberships.get(channelId);
    members?.delete(peer);
    this.broadcastVisible(channelId, "channel.member", { channelId, connectionId: peer.id, left: true });
    this.media.detach(peer.id);
    this.connections.broadcast(members, "channel.userLeft", { channelId, connectionId: peer.id, accountId: peer.account!.id });
    for (const observer of this.observers) observer.voiceLeft?.(peer, channelId);
    if (!members?.size) {
      this.connections.memberships.delete(channelId);
      this.media.releaseRoom(channelId);
      if (this.catalog.get(channelId)?.temporary) this.removeChannel(channelId);
    }
    if (peer.viewChannelId === channelId && this.catalog.get(channelId)?.passwordHash) this.unview(peer, true);
  }

  // Following a channel's chat from outside

  view(peer: Peer, channelId: string | null) {
    if (channelId) this.textChannel(peer, channelId);
    if (peer.viewChannelId === channelId) return;
    this.unview(peer);
    if (!channelId) return;
    peer.viewChannelId = channelId;
    const viewers = this.connections.viewers.get(channelId) ?? new Set<Peer>();
    viewers.add(peer);
    this.connections.viewers.set(channelId, viewers);
  }

  unview(peer: Peer, notify = false) {
    const channelId = peer.viewChannelId;
    if (!channelId) return;
    peer.viewChannelId = null;
    const viewers = this.connections.viewers.get(channelId);
    viewers?.delete(peer);
    if (!viewers?.size) this.connections.viewers.delete(channelId);
    if (notify) this.connections.event(peer, "channel.viewEnded", { channelId });
  }

  // Keeping connections within their access after it changes

  /** Removes a connection from channels and media it may no longer use. */
  recheck(peer: Peer) {
    const viewed = peer.viewChannelId ? this.catalog.get(peer.viewChannelId) : undefined;
    if (peer.viewChannelId && (!viewed || !this.canChat(peer, viewed))) this.unview(peer, true);
    if (!peer.channelId || peer.closed) return;
    const channel = this.catalog.find(peer.channelId);
    if (!this.canJoin(peer, channel)) {
      this.leave(peer);
      this.connections.event(peer, "channel.changed", { channelId: null });
      return;
    }
    const account = peer.account!;
    const canTalk = this.hasTalkPower(peer, channel);
    if (canTalk !== peer.canTalk) {
      peer.canTalk = canTalk;
      this.memberChanged(peer);
    }
    const canSpeak = this.canSpeak(peer, channel);
    if (!canSpeak) this.media.stopSending(peer.id);
    this.media.recheckVideo(peer.id, (source) => canSpeak && this.permissions.allowed(account, videoPermissions[source], channel));
    if (canSpeak) this.media.recheckWhispers(peer.id, (whisper) => this.canWhisper(peer, whisper));
  }

  recheckAll() {
    for (const group of this.connections.online.values()) for (const peer of [...group]) this.recheck(peer);
    for (const observer of this.observers) observer.accessChanged?.();
    this.connections.invalidateAll();
  }

  /**
   * Forgets the account's messages held in memory, after its stored ones were deleted, and tells every connection
   * to drop the messages it shows from the account.
   */
  messagesPurged(accountId: string) {
    this.liveText.removeMatching((message) => message.senderId === accountId);
    this.liveAttachments.removeSender(accountId);
    this.directMessages.forgetSender(accountId);
    this.connections.broadcastAll("messages.purged", { accountId });
  }

  removeChannel(id: string, actor?: string) {
    const name = this.catalog.find(id).name;
    this.db.transaction((tx) => {
      tx.delete(channels).where(eq(channels.id, id)).run();
      audit(tx, actor ?? null, "channel.deleted", id, { channelName: name });
    }, { behavior: "immediate" });
    for (const observer of this.observers) observer.channelRemoved?.(id);
    this.catalog.delete(id);
    this.permissions.forgetChannel(id);
    for (const peer of [...(this.connections.memberships.get(id) ?? [])]) {
      this.leave(peer);
      this.connections.event(peer, "channel.changed", { channelId: null });
    }
    for (const peer of [...(this.connections.viewers.get(id) ?? [])]) this.unview(peer, true);
    this.media.releaseRoom(id);
    this.liveText.removeMatching((message) => message.channelId === id);
    this.liveAttachments.removeChannel(id);
    this.connections.invalidateAll();
  }
}
