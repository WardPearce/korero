import type { channels, messages } from "../database/schema";
import type { Role } from "../database";
import type { Account, Session } from "../modules/auth";
import type { Request } from "../protocol";

export type Channel = typeof channels.$inferSelect;

/** The parts of a Bun WebSocket the realtime server uses. */
export type Socket = {
  sendText(data: string): number;
  ping(data: Buffer): number;
  close(code?: number, reason?: string): unknown;
  terminate(): unknown;
};

/** One WebSocket connection, from opening through authentication to close. */
export type Peer = {
  id: string;
  socket: Socket;
  /** The rate-limit key of the client address that opened the connection. */
  source: string;
  session: Session | null;
  account: Account | null;
  channelId: string | null;
  membershipEpoch: number;
  /** A channel whose chat this connection follows without joining it. */
  viewChannelId: string | null;
  /** Whether the client advertised support for end-to-end encrypted voice. */
  voiceE2ee: boolean;
  /** The account identity public key, loaded at authentication. */
  identityKey: string | null;
  connectedAt: number;
  latencyMs: number | null;
  probe?: { token: Buffer; sentAt: number };
  afk: boolean;
  afkMessage: string;
  /** `Date.now()` when the person last spoke or acted, for the server's AFK timer. */
  lastActiveAt: number;
  muted: boolean;
  deafened: boolean;
  adminMuted: boolean;
  adminDeafened: boolean;
  /**
   * A channel a moderator moved this connection into without its own `join` or `speak` grant.
   * The placement stands in for both grants there, behind a server mute that lasts until a
   * moderator lifts it or the connection leaves.
   */
  placedChannelId: string | null;
  placementMuted: boolean;
  /**
   * A moderator's temporary leave to speak in one channel regardless of its needed talk power.
   * It ends when the connection leaves that channel, a moderator revokes it, or `expiresAt` passes.
   */
  talkGrant: { channelId: string; expiresAt: number | null; actorId: string } | null;
  /** A pending request to talk in the current channel. Leaving clears it. */
  talkRequest: { message: string; requestedAt: number } | null;
  /** Whether the connection last passed the talk power check, to tell others when that changes. */
  canTalk: boolean;
  /** Unauthenticated connections close at this time. */
  deadline: number;
  closed: boolean;
  /** Requests received but not yet answered. */
  pending: number;
  queue: Promise<void>;
  /** The highest request ID answered so far. */
  latest: number;
  replayBytes: number;
  /** Recent replies, so a client retrying the same request gets the same answer. */
  replies: Map<number, { digest: string; reply: string; size: number }>;
};

export type AttachmentData = { name: string; size: number; data: Buffer };
export type AttachmentInfo = { name: string; size: number };

export type ReplyPreview = { id: string; senderId: string; senderName: string; text: string; attachmentName?: string; stickerId?: string };
export type ReplyReference = ReplyPreview | { id: string; missing: true };

/** A message kept only in memory, when channel history is not stored. */
export type MessageReference = Pick<typeof messages.$inferSelect, "id" | "channelId" | "senderId" | "recipientId"> & {
  /** What a reply to this live message shows. */
  preview?: ReplyPreview;
  stickerId?: string;
};

/** A live message's files, in order, with their total size. */
export type LiveAttachment = { message: MessageReference; files: AttachmentData[]; size: number; expiresAt: number };

export type Mentions = { accounts: string[]; roles: Role[] };
export type Reaction = { emoji: string; count: number; me: boolean };
export type StoredMessageRow = { message: typeof messages.$inferSelect; senderName: string };

export type AccountFilter = { after?: string; search?: string; role?: string; status?: "banned" | "active" };

/** The payload of the WebSocket request named `Type`. */
export type RequestPayload<Type extends Request["type"]> = Extract<Request, { type: Type }>["payload"];
export type ChannelChange = RequestPayload<"channel.edit" | "channel.create">;
