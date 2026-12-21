import type { ActivityClosed, ActivityDetail, ActivityGame, ActivitySignal, ActivitySummary } from "./activities.js";
/** A role's ID and current name. Roles can be renamed, so clients look names up by ID. */
export interface RoleSummary {
  id: string;
  name: string;
  mentionable: boolean;
  /** Clients leave the role out of member badges and show the member's next held role instead. */
  badgeHidden: boolean;
  /** One of the five roles every server has. Built-in roles can be renamed but never deleted. */
  builtIn: boolean;
}

export interface Account {
  id: string;
  displayName: string;
  /** The ID of the highest-ranked held role, used for display. Look its name up in {@link Snapshot.roles}. */
  role: string;
  /** The IDs of every held role, highest rank first. */
  roles?: string[];
  badge?: string | null;
  avatarId?: string | null;
}

export interface ChannelData {
  id: string;
  name: string;
  description: string;
  parentId: string | null;
  capacity: number | null;
  temporary: boolean;
  passwordRequired: boolean;
  backgroundImageUrl?: string | null;
  icon?: string | null;
  /** Voice, screen and camera media are end-to-end encrypted. Absent on older servers. */
  e2ee?: boolean;
  canEdit?: boolean;
  canDelete?: boolean;
  /** The account may delete other members' messages in this channel. */
  canDeleteMessages?: boolean;
  /** The server supports pins in this channel. */
  messagePins?: boolean;
  /** The server can search this channel's stored messages with `message.search`. */
  messageSearch?: boolean;
  canPinMessages?: boolean;
  /** The server stores reactions on this channel's messages. */
  messageReactions?: boolean;
  /**
   * The account may read and send this channel's messages, even without joining it.
   * Servers that predate outside chat omit this; chat then needs membership.
   */
  canChat?: boolean;
  canAttachFiles?: boolean;
  canReparent?: boolean;
  canSetPassword?: boolean;
  canMute?: boolean;
  canMove?: boolean;
  /**
   * On password-protected channels, whether the account has already entered the current password. It may
   * then join without the password and move others into the channel. Older servers omit it.
   */
  passwordUsed?: boolean;
  /**
   * On password-protected channels, whether the account's roles let it join, and move others in, without the
   * password. Older servers omit it.
   */
  canBypassPassword?: boolean;
  /** The account may set per-role permission overrides for this channel. */
  canManagePermissions?: boolean;
  canWhisperTo?: boolean;
  audioBitrate?: number | null;
  canSetAudioBitrate?: boolean;
  /** The talk power members need to speak here. Present on servers with talk power. */
  neededTalkPower?: number;
  /** The account may grant, revoke and dismiss requests to talk here. */
  canGrantTalk?: boolean;
  /** Present on servers with activities: whether the account may start, join, watch or manage this channel's activities. */
  canStartActivities?: boolean;
  canJoinActivities?: boolean;
  canSpectateActivities?: boolean;
  canManageActivities?: boolean;
}

export interface Member {
  connectionId: string;
  /** The account's identity key. Sent only in end-to-end encrypted channels. */
  publicKey?: string;
  accountId: string;
  displayName: string;
  muted: boolean;
  deafened: boolean;
  afk?: boolean;
  afkMessage?: string;
  adminMuted: boolean;
  adminDeafened?: boolean;
  role?: string;
  roles?: string[];
  badge?: string | null;
  speaking?: boolean;
  /** Whether the member passes the channel's talk power check, regardless of mute. Absent on older servers. */
  canTalk?: boolean;
  /** A moderator's temporary grant to talk in the current channel; `expiresAt` is null until they leave. */
  talkGranted?: { expiresAt: number | null } | null;
  /** A pending request to talk. */
  talkRequest?: { message: string; requestedAt: number } | null;
}

export interface Snapshot {
  connectionId: string;
  account: Account;
  channelId: string | null;
  totalUsers?: number;
  channels: ChannelData[];
  /** Online accounts. `roles` (highest rank first) and `badge` are left out by older servers. */
  presence: { accountId: string; displayName: string; connections: number; avatarId?: string | null; roles?: string[]; badge?: string | null }[];
  members: Member[];
  channelMembers?: Record<string, Member[]>;
  serverPermissions: string[];
  /** Every role on the server, highest rank first. Every other role field holds IDs from this list. */
  roles: RoleSummary[];
  /** IDs of the roles ranked below the account. */
  lowerRoles?: string[];
  /** IDs of the roles the account may give or take away. */
  assignableRoles?: string[];
  /** Sent to role managers. Changes whenever any account's roles change. */
  accountsRevision?: number;
  bannerImageUrl?: string | null;
  motd?: string;
  /** Formatted MOTD in the chat markup allowlist, when the message has formatting. */
  motdHtml?: string;
  targetAudioBitrate?: number;
  maxAttachmentBytes?: number;
  canReorderChannels?: boolean;
  /** IDs of the roles that messages may mention. */
  mentionableRoles?: string[];
  /** Set by servers that support the custom emoji and sticker catalog. */
  customEmojiCatalog?: true;
  /** The server catalog. Large catalogs are fetched separately after connecting. */
  customEmojis?: CustomEmoji[];
  canSendText?: boolean;
  canAttachFiles?: boolean;
  /** `canAttachFiles` is absent on servers without encrypted direct message files. */
  directMessages?: { maxBytes: number; persistent: boolean; offlineDelivery?: boolean; contactProof?: true; blockedAccounts?: string[];
    canSend?: boolean; canAttachFiles?: boolean };
  /** The server accepts a message ID alongside a history timestamp. */
  messageHistoryCursor?: boolean;
  pokeMaxLength?: number;
  canShareScreen?: boolean;
  canUseCamera?: boolean;
  whispers?: { producerId: string; from: string }[];
  screens?: ScreenShare[];
  cameras?: ScreenShare[];
  /** Activities in channels the account can see. Absent on servers without activities. */
  activities?: ActivitySummary[];
  /** The games this server offers. */
  activityGames?: ActivityGame[];
}

export interface ScreenShare {
  producerId: string;
  connectionId: string;
  audioProducerId?: string;
  screenNumber?: number;
  /** Number of distinct accounts watching this screen share. */
  viewerCount?: number;
  /** Present only on the broadcaster's connection. */
  viewerAccountIds?: string[];
}

export type MemberRequest =
  | { kind: "channel.move"; payload: { channelId: string } & ({ connectionId: string } | { connectionIds: string[] }) }
  | { kind: "moderation.mute"; payload: { connectionId: string; muted: boolean } }
  | { kind: "moderation.deafen"; payload: { connectionId: string; deafened: boolean } }
  /** Marks someone AFK. Only they can return from it. */
  | { kind: "moderation.afk"; payload: { connectionId: string } }
  | { kind: "moderation.ban"; payload: { accountId: string; expiresInSeconds?: number } }
  | { kind: "moderation.kick" | "moderation.unban"; payload: { accountId: string } }
  | { kind: "role.add" | "role.remove"; payload: { accountId: string; role: string } }
  /** Lets someone below the channel's talk power speak until they leave, it is revoked, or `expiresInSeconds` passes. */
  | { kind: "talk.grant"; payload: { connectionId: string; expiresInSeconds?: number | null } }
  | { kind: "talk.revoke" | "talk.dismissRequest"; payload: { connectionId: string } };

export interface Message {
  id: string;
  channelId: string | null;
  recipientId?: string | null;
  senderId: string;
  senderName?: string;
  createdAt: number;
  text: string;
  html?: string;
  /** UUID of a custom sticker sent as a standalone message. */
  stickerId?: string;
  editedAt?: number | null;
  pinnedAt?: number | null;
  /** Attached files in upload order. Download one with its index. */
  attachments?: { name: string; size: number }[];
  /** The message this one answers. `missing` once the original is deleted or expires. */
  replyTo?: ReplyPreview | { id: string; missing: true };
  mentions?: MessageMentions;
  /** Present only on stored messages with reactions; `me` reflects the reading account. */
  reactions?: MessageReaction[];
}

/** A photo, video or looping GIF attached to a post. Every URL is `https`. */
export interface LinkPreviewMedia {
  type: "image" | "video" | "gif";
  url: string;
  thumbnail: string | null;
  width: number | null;
  height: number | null;
}

/** An X post. `text` is plain text with line breaks kept; `publishedAt` is ISO 8601. */
export interface LinkPreviewPost {
  url: string;
  authorName: string;
  authorHandle: string;
  authorAvatar: string | null;
  text: string;
  publishedAt: string | null;
  replies: number | null;
  reposts: number | null;
  likes: number | null;
  media: LinkPreviewMedia[];
  /** The post this one quotes; quotes are not nested further. */
  quote: LinkPreviewPost | null;
}

/**
 * Page metadata from `GET /api/v1/chat/link-preview`. `kind` is `image` or `video` when the URL serves that media
 * directly, and `post` when `post` describes an X post. Fields after `themeColor` may be missing from older servers.
 */
export interface LinkPreview {
  url: string;
  kind: "page" | "image" | "video" | "post";
  title: string | null;
  description: string | null;
  siteName: string | null;
  /** An `https` image the client loads from its host. */
  image: string | null;
  themeColor: string | null;
  /** Show `image` wide rather than as a thumbnail. */
  largeImage?: boolean;
  author?: string | null;
  /** ISO 8601. */
  publishedAt?: string | null;
  /** The site's `https` icon. */
  icon?: string | null;
  /** An `https` MP4 or WebM file. */
  video?: string | null;
  post?: LinkPreviewPost | null;
}

export interface ReplyPreview {
  id: string;
  senderId: string;
  senderName: string;
  /** Up to 120 characters of the original text. */
  text: string;
  attachmentName?: string;
  stickerId?: string;
}

export type CustomEmojiKind = "emoji" | "sticker";

export interface CustomEmoji {
  id: string;
  kind: CustomEmojiKind;
  name: string;
  mime: string;
  size: number;
  width: number;
  height: number;
  animated: boolean;
  createdBy: string | null;
  createdAt: number;
}

export interface CustomEmojiLimits {
  emojiBytes: number;
  stickerBytes: number;
  emojiSide: number;
  stickerSide: number;
  storageBytes: number;
  count: number;
}

export type CustomEmojiOperation = "emoji.rename" | "emoji.delete";

export interface MessageMentions {
  accounts: string[];
  roles: string[];
}

export interface MessageReaction {
  /** A Unicode emoji grapheme or `custom:<uuid>`. */
  emoji: string;
  count: number;
  me: boolean;
}

/** Sent to each mentioned reader, including those not following the channel. */
export interface MessageMention {
  channelId: string;
  messageId: string;
  senderId: string;
  senderName: string;
  text: string;
}

export interface ReactionChange {
  channelId: string;
  messageId: string;
  emoji: string;
  count: number;
  accountId: string;
  reacted: boolean;
}

export interface PinCursor {
  id: string;
  pinnedAt: number;
}

export interface PinnedMessagePage {
  messages: (PinCursor & Pick<Message, "senderId" | "senderName" | "createdAt" | "text" | "stickerId"> & { attachmentName: string | null })[];
  next: PinCursor | null;
}

export interface SearchCursor {
  id: string;
  createdAt: number;
}

export interface MessageSearchPage {
  /** `text` is a preview of up to 240 characters around the first match, with "…" where it was cut. */
  messages: (SearchCursor & Pick<Message, "senderId" | "senderName" | "text"> & { attachmentName: string | null })[];
  next: SearchCursor | null;
}

export interface DirectMessageReference {
  id: string;
  senderId: string;
  recipientId: string;
}

export interface DirectMessage extends DirectMessageReference {
  createdAt: number;
  /** Set when the sender replaced the ciphertext after sending. */
  editedAt?: number | null;
  nonce: string;
  ciphertext: string;
  signature: string;
  /** Present on packets queued while the recipient was offline. */
  senderName?: string;
}

export type DirectMessageChange =
  | { type: "edit"; message: DirectMessage }
  | { type: "delete"; message: DirectMessageReference };

export function isSameDirectMessage(a: DirectMessageReference, b: DirectMessageReference) {
  return a.id === b.id && a.senderId === b.senderId && a.recipientId === b.recipientId;
}

export interface Poke {
  id: string;
  senderId: string;
  senderName: string;
  recipientId: string;
  message?: string;
}

export type DirectOperation = "direct.peer" | "direct.inbox" | "direct.history" | "direct.send" | "direct.edit" | "direct.delete" | "direct.poke"
  | "direct.contactChallenge" | "direct.contactProof" | "direct.block";

export interface DirectContactProof {
  accountId: string;
  nonce: string;
  /** Present only in a response from the challenged account. */
  signature?: string;
}

/** A received typing ping. `channelId` is absent for direct messages; `at` is the receiver's clock. */
export interface TypingEntry { channelId?: string; accountId: string; displayName: string; at: number }
/** How long a typing indicator lasts after its most recent ping. */
export const typingExpiryMs = 6000;

export interface VoiceState {
  /** Server origin of the desktop session that produced this state. */
  origin?: string;
  phase: "offline" | "connecting" | "online" | "reconnecting" | "error";
  snapshot: Snapshot | null;
  messages: Message[];
  /** Whether more channel history can be requested, once the initial request settles. */
  channelHistory?: Record<string, boolean>;
  /** Changes when a channel's stored messages are edited, deleted, pinned or unpinned. */
  messageRevisions?: Record<string, number>;
  directMessages?: DirectMessage[];
  /** A live change to apply to any history the client has already loaded. */
  directChange?: DirectMessageChange;
  contactProof?: DirectContactProof;
  lastPoke?: Poke | null;
  /** The latest message that mentioned this account or one of its roles. */
  lastMention?: MessageMention | null;
  /** Recent typing pings from other accounts; filter by `at` against `typingExpiryMs` when showing them. */
  typing?: TypingEntry[];
  speaking: string[];
  voice: "idle" | "active" | "muted" | "deafened" | "error";
  voiceError: string | null;
  whisperChannelId?: string | null;
  /** The activity this connection plays in or watches. */
  activity?: ActivityDetail | null;
  activitySignals?: ActivitySignal[];
  /** The activity that closed in this state update. */
  activityClosed?: ActivityClosed;
  error: string | null;
  /** The close code of a dropped server connection, such as 4403 for a kick. */
  closeCode?: number;
}

export interface ServerInfo {
  name: string;
  serverId: string;
  voiceE2ee?: boolean;
  identityAuthentication?: boolean;
  identityEnrollment?: boolean;
  channelBackgrounds?: boolean;
  channelIcons?: boolean;
  profilePictures?: boolean;
  customEmojis?: boolean;
  customEmojiLimits?: CustomEmojiLimits;
  maxAttachmentBytes?: number;
  richChat?: boolean;
  typingIndicators?: boolean;
  /** Channels have a needed talk power, and members can request to talk. */
  talkPower?: boolean;
  /** The server runs game activities in voice channels. */
  activities?: boolean;
  maxWebSocketBytes?: number;
  screenSharing?: boolean;
  channelAudioQuality?: boolean;
  serverAdministration?: boolean;
  extendedServerAdministration?: boolean;
  passwordRequired?: boolean;
  invitationPasswordBypass?: boolean;
  bannerImageUrl?: string | null;
  registration: "open" | "invitation" | "admin" | "disabled";
  setupRequired: boolean;
  /** The host issued a setup token from the CLI to restore Owner access to a server that has an Owner. */
  ownerRecovery?: boolean;
  version: string;
}

export interface RelayResponse {
  status: number;
  body: unknown;
}

export const offline: VoiceState = {
  phase: "offline",
  snapshot: null,
  messages: [],
  speaking: [],
  voice: "idle",
  voiceError: null,
  error: null,
};

