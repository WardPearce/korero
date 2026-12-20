import { serverOrigin, webTransport } from "./transport.js";
import type { Account, CustomEmoji, CustomEmojiKind, CustomEmojiLimits, LinkPreview, ServerInfo } from "./types.js";
import type { DirectPacket } from "./direct-crypto.js";

type Query = Record<string, string | number | boolean | undefined>;
type QueryOptions<T extends Query> = { query: T };
type Requester = (request: Request) => Promise<Response>;
type Empty = Record<string, never>;

export type ApiResult<T> =
  | { data: T; error: null; status: number }
  | { data: null; error: { status: number; value: unknown }; status: number };

export type ChannelPermission = "join" | "speak" | "text" | "deleteChannels" | "mute" |
  "attachFiles" | "shareScreen" | "useCamera" | "whisper" | "pinMessages" |
  "startActivities" | "joinActivities" | "spectateActivities" | "manageActivities" | "grantTalkPower" | "bypassChannelPassword";
export type Permission = ChannelPermission | "createChannels" | "editChannels" | "move" | "kick" |
  "ban" | "manageRoles" | "manageInvitations" | "manageSettings" | "viewAdmin" | "sendDirectMessages" | "removeChannels" | "manageEmojis";

export interface ChannelPermissionTable {
  editable: ChannelPermission[];
  roles: { id: string; name: string; permissions: Record<ChannelPermission, { allow: boolean | null; inherited: boolean }> }[];
}

export interface AccountPage {
  accounts: (Account & { editable: boolean; badgeEditable?: boolean; bannable: boolean; banned: boolean; bannedUntil?: number | null;
    /** Present and true for an account deleted while banned, which only remains until its ban ends. */
    deleted?: boolean })[];
  next: string | null;
  /** IDs of the roles the caller can assign. */
  roles: string[];
  /** IDs of every role on the server, including those the caller cannot assign. */
  allRoles: string[];
  builtInRoles: (RoleDefinition & { editable: boolean; defaultPermissions: Permission[] })[];
  customRoles: RoleDefinition[];
  assignablePermissions: Permission[];
  canDefineRoles: boolean;
  /** The ID of the role new accounts get. */
  defaultRole: string;
  registrationPermissions: Permission[];
}

export type AccountQuery = {
  after?: string;
  /** Matches part of the display name or the start of the account ID. */
  search?: string;
  /** A role ID. */
  role?: string;
  status?: "banned" | "active";
};

export interface RoleDefinition {
  id: string;
  name: string;
  permissions: Permission[];
  mentionable: boolean;
  /** Clients leave the role out of member badges. */
  badgeHidden: boolean;
  /** Holders may speak where a channel's `neededTalkPower` is at most this. Absent on servers without talk power. */
  talkPower?: number;
  /** The caller may rename the role and hide its badge. Present in account listings. */
  renamable?: boolean;
}

export interface RoleCreation {
  name: string;
  permissions: Permission[];
  mentionable?: boolean;
  badgeHidden?: boolean;
  talkPower?: number;
}

/** Omitted fields keep their current value. */
export interface RoleEdit {
  id: string;
  name?: string;
  permissions?: Permission[];
  mentionable?: boolean;
  badgeHidden?: boolean;
  talkPower?: number;
}

export interface AuditPage {
  events: {
    id: number;
    action: string;
    actorId: string | null;
    actorName: string | null;
    targetId: string | null;
    targetName: string | null;
    createdAt: number;
    details: Record<string, string | number | boolean | string[] | null> | null;
  }[];
  next: number | null;
}

export interface ServerPreferences {
  motd: string;
  motdHtml: string;
  /** Role IDs. */
  defaultRole: string;
  canSetDefaultRole: boolean;
  defaultRoles: string[];
  defaultAudioBitrate: number | null;
  configuredAudioBitrate: number;
  audioBitrateLocked: boolean;
  maxAttachmentMiB: number;
  maxSupportedAttachmentMiB: number;
  /** Minutes without speaking or acting before the server marks a voice connection AFK. Zero turns it off. Absent on older servers. */
  afkTimeoutMinutes?: number;
  maxAfkTimeoutMinutes?: number;
}

export interface Invitation {
  id: string;
  createdBy: string;
  expiresAt: number | null;
  usesLeft: number | null;
  revokedAt: number | null;
  /** Accounts that registered through this invitation. */
  uses: number;
}

export interface InvitationAnalytics {
  /** Everyone who created a visible invitation, most uses first. */
  inviters: { accountId: string; displayName: string; invitations: number; uses: number }[];
  /** The most recent registrations through an invitation, newest first. */
  redemptions: {
    invitationId: string; redeemedAt: number; accountId: string; displayName: string;
    invitedBy: string; invitedByName: string;
  }[];
}

export interface StorageBudget { used: number; limit: number }

export interface ServerMetrics {
  sampledAt: number;
  connections: { users: number; connections: number; voiceChannels: number; maxUsers: number };
  /** Live RTP bitrates in bits per second, summed over every open media transport. */
  bandwidth: { inboundBitrate: number; outboundBitrate: number; transports: number; egressLimit: number };
  /** Bytes used against each configured storage budget. */
  storage: {
    messages: StorageBudget;
    attachments: StorageBudget & { enabled: boolean };
    customEmojis?: StorageBudget & { count: number; countLimit: number };
    hostedAccounts: StorageBudget & { accounts: number; accountLimit: number; registration: "open" | "closed" };
    database: { bytes: number };
  };
}

export interface ConnectionDetails {
  displayName: string;
  channelName: string | null;
  connectedSeconds: number;
  latencyMs: number | null;
}

export interface AccountSession {
  id: string;
  deviceName: string;
  createdAt: number;
  lastActive: number;
  expiresAt: number;
  /** Whether this session authenticated the request. Older servers may omit this field. */
  current?: boolean;
}

export interface ServerCapabilities {
  protocolVersions: number[];
  websocketPath: string;
  audio: string;
  targetAudioBitrate: number;
  heartbeatSeconds: number;
  maxWebSocketBytes: number;
  udp: boolean;
  tcp: boolean;
  textPersistence: boolean;
  customEmojis?: boolean;
  customEmojiLimits?: CustomEmojiLimits;
}

export interface AttachmentUpload {
  connectionId: string;
  channelId: string;
  text: string;
  html?: string;
  replyTo?: string;
  mentions?: { accounts?: string[]; roles?: string[] };
  /** One to `maxAttachmentsPerMessage` files, each with standard padded base64 `data`. */
  files: { name: string; data: string }[];
}

/** A direct message packet with its files, each encrypted with `encryptDirectAttachment`. */
export interface DirectAttachmentUpload extends DirectPacket {
  connectionId: string;
  /** One to `maxAttachmentsPerMessage` encrypted files, each with standard padded base64 `data`, in the order the message lists them. */
  files: { data: string }[];
}

/** Files one channel message can carry. */
export const maxAttachmentsPerMessage = 10;

export interface ChannelOrder {
  channelId: string;
  targetId: string;
  placement: "before" | "after" | "inside";
  parentId?: string | null;
}

/** Typed v1 HTTP endpoints. The requester supplies credentials and any platform transport. */
export function createApi(origin: string, send: Requester = (request) => webTransport.fetch(request, { timeout: 8000 })) {
  async function request<T>(method: string, path: string, body?: unknown, query?: Query): Promise<ApiResult<T>> {
    const url = new URL("/api/v1/" + path, origin);
    for (const [key, value] of Object.entries(query ?? {})) {
      if (value !== undefined) url.searchParams.set(key, String(value));
    }
    const response = await send(new Request(url, {
      method,
      headers: body === undefined ? undefined : { "content-type": "application/json" },
      body: body === undefined ? undefined : JSON.stringify(body),
    }));
    const text = await response.text();
    let value: unknown = text;
    if (text) {
      try { value = JSON.parse(text); } catch {}
    } else value = null;
    const { status } = response;
    return response.ok ? { data: value as T, error: null, status } : { data: null, error: { status, value }, status };
  }

  const accountPicture = Object.assign(
    ({ accountId }: { accountId: string }) => ({
      get: () => request<{ avatarId: string | null; data: string | null }>("GET", "account/picture/" + encodeURIComponent(accountId)),
    }),
    { patch: (body: { data: string | null }) => request<{ avatarId: string | null }>("PATCH", "account/picture", body) },
  );
  const attachments = Object.assign(
    ({ messageId }: { messageId: string }) => ({
      /** `index` picks the message's file, from 0. */
      get: ({ query }: QueryOptions<{ connectionId: string; index?: number }>) =>
        request<{ data: string }>("GET", "chat/attachments/" + encodeURIComponent(messageId), undefined, query),
    }),
    { post: (body: AttachmentUpload) => request<{ messageId: string }>("POST", "chat/attachments", body) },
  );
  const directAttachments = Object.assign(
    ({ messageId }: { messageId: string }) => ({
      /** `index` picks the message's file, from 0. The data is still encrypted. */
      get: ({ query }: QueryOptions<{ connectionId: string; index?: number }>) =>
        request<{ data: string }>("GET", "direct/attachments/" + encodeURIComponent(messageId), undefined, query),
    }),
    { post: (body: DirectAttachmentUpload) => request<{ messageId: string; queued: boolean }>("POST", "direct/attachments", body) },
  );
  const channels = Object.assign(
    ({ id }: { id: string }) => {
      const path = "channels/" + encodeURIComponent(id) + "/permissions";
      return { permissions: {
        get: () => request<ChannelPermissionTable>("GET", path),
        patch: (body: { changes: { role: string; permission: ChannelPermission; allow: boolean | null }[] }) =>
          request<ChannelPermissionTable>("PATCH", path, body),
      } };
    },
    { order: { patch: (body: ChannelOrder) => request<Empty>("PATCH", "channels/order", body) } },
  );
  const invitations = Object.assign(
    ({ id }: { id: string }) => {
      const path = "admin/invitations/" + encodeURIComponent(id);
      return {
        patch: (body: { expiresAt?: number | null; usesLeft?: number | null }) => request<Invitation>("PATCH", path, body),
        delete: () => request<Empty>("DELETE", path),
      };
    },
    {
      get: () => request<{ invitations: Invitation[] }>("GET", "admin/invitations"),
      analytics: { get: () => request<InvitationAnalytics>("GET", "admin/invitations/analytics") },
      post: (body: { expiresAt?: number; expiresInSeconds?: number; uses?: number }) =>
        request<Pick<Invitation, "id" | "expiresAt" | "usesLeft"> & { token: string }>("POST", "admin/invitations", body),
    },
  );

  return {
    server: {
      info: { get: () => request<ServerInfo>("GET", "server/info") },
      capabilities: { get: () => request<ServerCapabilities>("GET", "server/capabilities") },
    },
    account: {
      get: () => request<Account>("GET", "account"),
      patch: (body: { displayName: string }) => request<Account>("PATCH", "account", body),
      /** Deletes the account and everything it sent on this server. */
      delete: () => request<Empty>("DELETE", "account"),
      picture: accountPicture,
      sessions: Object.assign(
        ({ id }: { id: string }) => ({ delete: () => request<Empty>("DELETE", "account/sessions/" + encodeURIComponent(id)) }),
        { get: () => request<AccountSession[]>("GET", "account/sessions") },
      ),
    },
    connections: ({ id }: { id: string }) => ({
      get: () => request<ConnectionDetails>("GET", "connections/" + encodeURIComponent(id)),
    }),
    channels,
    emojis: {
      list: () => request<{ customEmojis: CustomEmoji[] }>("GET", "emojis"),
      get: (id: string) => request<{ mime: string; data: string }>("GET", "emojis/" + encodeURIComponent(id)),
      post: (body: { kind: CustomEmojiKind; name: string; data: string }) => request<CustomEmoji>("POST", "emojis", body),
    },
    direct: { attachments: directAttachments },
    chat: {
      attachments,
      linkPreview: {
        get: ({ query }: QueryOptions<{ url: string }>) => request<{ preview: LinkPreview | null }>("GET", "chat/link-preview", undefined, query),
        /** A preview image fetched by the server, so its host does not see the reader's address. */
        image: { get: ({ query }: QueryOptions<{ url: string }>) =>
          request<{ mime: string; data: string }>("GET", "chat/link-preview/image", undefined, query) },
      },
    },
    admin: {
      accounts: {
        get: (options?: QueryOptions<AccountQuery>) => request<AccountPage>("GET", "admin/accounts", undefined, options?.query),
        roles: {
          post: (body: { accountId: string; role: string }) => request<{ roles: string[] }>("POST", "admin/accounts/roles", body),
          delete: (body: { accountId: string; role: string }) => request<{ roles: string[] }>("DELETE", "admin/accounts/roles", body),
        },
      },
      badges: { patch: (body: { accountId: string; badge: string | null }) => request<{ badge: string | null }>("PATCH", "admin/badges", body) },
      roles: {
        post: (body: RoleCreation) => request<RoleDefinition>("POST", "admin/roles", body),
        definition: {
          patch: (body: RoleEdit) => request<RoleDefinition>("PATCH", "admin/roles/definition", body),
          delete: (body: { id: string }) => request<Empty>("DELETE", "admin/roles/definition", body),
        },
      },
      audit: { get: (options?: QueryOptions<{ before?: number; prefix?: string; actorId?: string }>) =>
        request<AuditPage>("GET", "admin/audit", undefined, options?.query) },
      metrics: { get: () => request<ServerMetrics>("GET", "admin/metrics") },
      preferences: {
        get: () => request<ServerPreferences>("GET", "admin/preferences"),
        patch: (body: Partial<Pick<ServerPreferences, "motd" | "motdHtml" | "defaultRole" | "defaultAudioBitrate" | "maxAttachmentMiB" | "afkTimeoutMinutes">>) =>
          request<ServerPreferences>("PATCH", "admin/preferences", body),
      },
      banner: { patch: (body: { bannerImageUrl: string | null }) => request<typeof body>("PATCH", "admin/banner", body) },
      invitations,
      password: {
        get: () => request<{ passwordRequired: boolean; passwordLocked: boolean }>("GET", "admin/password"),
        patch: (body: { password: string | null }) => request<{ passwordRequired: boolean }>("PATCH", "admin/password", body),
      },
    },
  };
}

/** Public server information is available before signing in. */
export function serverApi(address: string) {
  return createApi(serverOrigin(address)).server;
}
