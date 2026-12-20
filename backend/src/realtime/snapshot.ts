import { count, isNull } from "drizzle-orm";
import { LOBBY, permissions, type Permission } from "../database";
import { accounts } from "../database/schema";
import { pokeMaxLength } from "../protocol";
import { compareChannels } from "./catalog";
import { customEmojiPage } from "./constants";
import type { Hub } from "./hub";
import type { Channel, Peer } from "./types";

/** What the connection may do with a channel's chat. */
export function chatPermissions(hub: Hub, peer: Peer, channel: Channel) {
  const persistence = hub.config.messaging.persistence;
  const canChat = hub.canChat(peer, channel);
  return { canChat, canAttachFiles: canChat && hub.permissions.allowed(peer.account!, "attachFiles", channel),
    messagePins: persistence, messageSearch: persistence, messageReactions: persistence,
    canPinMessages: persistence && canChat && hub.permissions.allowed(peer.account!, "pinMessages", channel) };
}

/** Everything a client needs to draw the server as this connection sees it. */
export function snapshot(hub: Hub, peer: Peer) {
  const { catalog, connections, media, settings } = hub;
  const account = peer.account!;
  const allowed = (permission: Permission, channel?: Channel) => hub.permissions.allowed(account, permission, channel);
  const joinedChannel = peer.channelId ? catalog.find(peer.channelId) : undefined;
  const canSpeak = !!joinedChannel && hub.canSpeak(peer, joinedChannel);
  const canSendText = !!joinedChannel && allowed("text", joinedChannel);
  const canWhisper = canSpeak && allowed("whisper", joinedChannel);
  const visible = [...catalog.values()].filter((channel) => hub.canJoin(peer, channel));
  const visibleIds = new Set(visible.map(({ id }) => id));
  const parentIds = new Set([...catalog.values()].map(({ parentId }) => parentId));
  const lowerRoles = hub.permissions.lowerRoles(account);
  const { totalUsers } = hub.db.select({ totalUsers: count() }).from(accounts).where(isNull(accounts.deletedAt)).get()!;
  const canManageRoles = allowed("manageRoles");
  const passwordEntries = hub.channelPasswordEntries(account.id);

  const describeChannel = (channel: Channel) => {
    const { id, name, parentId, description, position, capacity, temporary, passwordHash, backgroundImageUrl, icon } = channel;
    const canEdit = allowed("editChannels", channel);
    return { id, name, parentId: parentId && visibleIds.has(parentId) ? parentId : null, description, position, capacity,
      temporary, passwordRequired: !!passwordHash, backgroundImageUrl: settings.visibleImage(backgroundImageUrl), icon,
      audioBitrate: channel.audioBitrate, neededTalkPower: channel.neededTalkPower, e2ee: channel.e2ee,
      canGrantTalk: allowed("grantTalkPower", channel),
      canWhisperTo: id !== peer.channelId && canWhisper && allowed("speak", channel) && allowed("whisper", channel),
      canSetAudioBitrate: allowed("manageSettings") && canEdit,
      canDeleteMessages: allowed("deleteChannels", channel),
      ...chatPermissions(hub, peer, channel),
      canEdit, canReparent: canEdit && id !== LOBBY,
      canDelete: id !== LOBBY && !parentIds.has(id) && allowed("removeChannels", channel),
      canSetPassword: id !== LOBBY && canEdit,
      canMute: allowed("mute") && allowed("mute", channel),
      canMove: allowed("move", channel),
      ...(passwordHash ? { passwordUsed: passwordEntries.get(id) === passwordHash,
        canBypassPassword: allowed("bypassChannelPassword", channel) } : {}),
      canManagePermissions: hub.permissions.canManageChannelPermissions(account, channel),
      ...Object.assign({}, ...hub.observers.map((observer) => observer.channelSnapshot?.(peer, channel))) };
  };

  return { connectionId: peer.id, account, channelId: peer.channelId, totalUsers,
    whispers: peer.channelId ? media.whispers(peer.channelId) : [],
    screens: peer.channelId ? media.screens(peer.channelId, peer.id) : [],
    cameras: peer.channelId ? media.cameras(peer.channelId) : [],
    canSendText,
    canAttachFiles: canSendText && allowed("attachFiles", joinedChannel),
    directMessages: { maxBytes: hub.directMessages.maxBytes, persistent: hub.config.messaging.persistence,
      offlineDelivery: true, contactProof: true, blockedAccounts: hub.directMessages.blockedAccounts(account.id), canSend: allowed("sendDirectMessages"),
      canAttachFiles: allowed("sendDirectMessages") && allowed("attachFiles") },
    pokeMaxLength,
    canShareScreen: canSpeak && allowed("shareScreen", joinedChannel),
    canUseCamera: canSpeak && allowed("useCamera", joinedChannel),
    channels: visible.sort(compareChannels).map(describeChannel),
    presence: [...connections.online.values()].map((group) => {
      const { id, displayName, avatarId, roles, badge } = group.values().next().value!.account!;
      return { accountId: id, displayName, avatarId, roles, badge, connections: group.size };
    }),
    members: peer.channelId ? [...(connections.memberships.get(peer.channelId) ?? [])].map((member) => hub.member(member)) : [],
    channelMembers: Object.fromEntries(visible.filter(({ id }) => connections.memberships.has(id)).map(({ id }) =>
      [id, [...connections.memberships.get(id)!].map((member) => hub.treeMember(member, id, peer))])),
    serverPermissions: permissions.filter((permission) => allowed(permission)),
    lowerRoles,
    assignableRoles: canManageRoles ? lowerRoles.filter((role) => hub.permissions.holdsRoleGrants(account, role)) : [],
    ...canManageRoles ? { accountsRevision: hub.accountsRevision } : {},
    bannerImageUrl: settings.bannerImageUrl,
    motd: settings.motd,
    ...settings.motdHtml ? { motdHtml: settings.motdHtml } : {},
    targetAudioBitrate: settings.targetAudioBitrate,
    messageHistoryCursor: true,
    maxAttachmentBytes: settings.maxAttachmentBytes,
    canReorderChannels: visible.some((channel) => allowed("editChannels", channel)),
    mentionableRoles: hub.permissions.mentionable(),
    /** Every role's name, highest rank first. Everything else refers to roles by ID. */
    roles: hub.permissions.byRank().map((id) => ({ id, name: hub.permissions.nameOf(id)!, mentionable: hub.permissions.isMentionable(id),
      badgeHidden: hub.permissions.isBadgeHidden(id), builtIn: !hub.permissions.isCustom(id) })),
    customEmojiCatalog: true,
    ...Object.assign({}, ...hub.observers.map((observer) => observer.snapshot?.(peer))),
    ...hub.customEmojis.usage().count <= customEmojiPage ? { customEmojis: hub.customEmojis.list() } : {},
  };
}
