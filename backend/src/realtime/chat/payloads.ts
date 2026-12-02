import { and, count, eq, gte, inArray, sql } from "drizzle-orm";
import type { Store } from "../../database";
import { accounts, attachments, messageMentions, messageReactions, messages } from "../../database/schema";
import type { MessageStorage } from "../../modules/message-storage";
import { replyPreviewLength } from "../constants";
import type { AttachmentInfo, Mentions, Reaction, ReplyPreview, ReplyReference, StoredMessageRow } from "../types";

/** A message as clients receive it, leaving out empty optional fields. */
export function messagePayload({ html, pinnedAt, replyToId, stickerId, ...message }: typeof messages.$inferSelect, senderName: string,
  files: AttachmentInfo[] = [],
  extra: { replyTo?: ReplyReference; mentions?: Mentions; reactions?: Reaction[] } = {}) {
  const { replyTo, mentions, reactions } = extra;
  return { ...message, senderName, ...(html ? { html } : {}), ...(files.length ? { attachments: files } : {}), ...(pinnedAt ? { pinnedAt } : {}),
    ...(replyTo ? { replyTo } : replyToId ? { replyTo: { id: replyToId, missing: true as const } } : {}),
    ...(mentions && (mentions.accounts.length || mentions.roles.length) ? { mentions } : {}),
    ...(stickerId ? { stickerId } : {}), ...(reactions?.length ? { reactions } : {}) };
}

export type MessagePayload = ReturnType<typeof messagePayload>;

/** Reads stored channel messages and decorates them for clients. */
export class StoredMessages {
  constructor(private readonly db: Store, private readonly storage: MessageStorage) {}

  /** Stored messages older than this are no longer readable. */
  cutoff() { return this.storage.channelCutoff(); }

  /** Messages joined with their sender's name. */
  withSender() {
    return this.db.select({ message: messages, senderName: accounts.displayName })
      .from(messages).innerJoin(accounts, eq(accounts.id, messages.senderId));
  }

  /** The preview a reply shows of the message it answers, if that message is still readable in the channel. */
  replyPreview(channelId: string, messageId: string): ReplyPreview | undefined {
    const row = this.previewQuery().where(and(eq(messages.id, messageId), eq(messages.channelId, channelId), gte(messages.createdAt, this.cutoff()))).get();
    if (!row) return undefined;
    const { channelId: _, ...preview } = row;
    return toPreview(preview);
  }

  /** Stored messages with their reply previews, mentions and reactions, as `readerId` sees them. */
  payloads(rows: StoredMessageRow[], readerId: string) {
    const ids = rows.map(({ message }) => message.id);
    const replyIds = [...new Set(rows.flatMap(({ message }) => message.replyToId ? [message.replyToId] : []))];
    const previews = new Map<string, { channelId: string | null; preview: ReplyPreview }>();
    for (const { channelId, ...row } of replyIds.length
      ? this.previewQuery().where(and(inArray(messages.id, replyIds), gte(messages.createdAt, this.cutoff()))).all() : []) {
      previews.set(row.id, { channelId, preview: toPreview(row) });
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
      return messagePayload(message, senderName, files.get(message.id),
        { replyTo, mentions: mentions.get(message.id), reactions: reactions.get(message.id) });
    });
  }

  private previewQuery() {
    return this.db.select({ id: messages.id, channelId: messages.channelId, senderId: messages.senderId, senderName: accounts.displayName,
      text: sql<string>`substr(${messages.text}, 1, ${replyPreviewLength})`, attachmentName: attachments.name, stickerId: messages.stickerId })
      .from(messages).innerJoin(accounts, eq(accounts.id, messages.senderId))
      .leftJoin(attachments, and(eq(attachments.messageId, messages.id), eq(attachments.position, 0)));
  }
}

function toPreview({ attachmentName, stickerId, ...preview }: Omit<ReplyPreview, "attachmentName" | "stickerId"> &
  { attachmentName: string | null; stickerId: string | null }): ReplyPreview {
  return { ...preview, ...(attachmentName ? { attachmentName } : {}), ...(stickerId ? { stickerId } : {}) };
}

/** Keeps entries in order until their JSON would pass `budget` bytes. */
export function withinBudget<T>(entries: readonly T[], budget: number) {
  const result: T[] = [];
  let bytes = 0;
  for (const entry of entries) {
    bytes += Buffer.byteLength(JSON.stringify(entry)) + 1;
    if (bytes > budget) break;
    result.push(entry);
  }
  return result;
}
