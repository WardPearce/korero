import { and, desc, eq, gte, isNotNull, lt, sql } from "drizzle-orm";
import { accounts, attachments, messages } from "../../database/schema";
import { fail } from "../../security/errors";
import { responseByteBudget } from "../constants";
import type { Hub } from "../hub";
import { withinBudget } from "../response";
import type { Peer, RequestPayload } from "../types";
import { StoredMessages } from "./payloads";
import { minimumSearchLength } from "../../modules/message-search-worker";

/** Reading a channel's stored messages: pages of history, pins, search and the messages around one. */
export class ChatHistory {
  readonly stored: StoredMessages;

  constructor(private readonly hub: Hub) {
    this.stored = new StoredMessages(hub.db, hub.messageStorage);
  }

  private get persistence() { return this.hub.config.messaging.persistence; }

  /** Newest first, older than the cursor when one is given. */
  page(peer: Peer, { channelId, before, beforeId }: RequestPayload<"message.history">) {
    const channel = this.hub.textChannel(peer, channelId);
    if (beforeId !== undefined && before === undefined) fail("INVALID_REQUEST");
    if (!this.persistence) return [];
    const rows = this.stored.withSender().where(and(eq(messages.channelId, channel.id), gte(messages.createdAt, this.stored.cutoff()),
      before === undefined ? undefined : beforeId === undefined ? lt(messages.createdAt, before)
        : sql`(${messages.createdAt}, ${messages.id}) < (${before}, ${beforeId})`))
      .orderBy(desc(messages.createdAt), desc(messages.id)).limit(100).all();
    return withinBudget(this.stored.payloads(rows, peer.account!.id), responseByteBudget);
  }

  pins(peer: Peer, { channelId, before }: RequestPayload<"message.pins">) {
    const channel = this.hub.textChannel(peer, channelId);
    if (!this.persistence) return { messages: [], next: null };
    const { db } = this.hub;
    const rows = db.select({ id: messages.id, senderId: messages.senderId, senderName: accounts.displayName, createdAt: messages.createdAt, pinnedAt: messages.pinnedAt,
      text: sql<string>`substr(${messages.text}, 1, 240)`, attachmentName: attachments.name, stickerId: messages.stickerId })
      .from(messages).innerJoin(accounts, eq(accounts.id, messages.senderId)).leftJoin(attachments, and(eq(attachments.messageId, messages.id), eq(attachments.position, 0)))
      .where(and(eq(messages.channelId, channel.id), gte(messages.createdAt, this.stored.cutoff()), isNotNull(messages.pinnedAt),
        before && sql`(${messages.pinnedAt}, ${messages.id}) < (${before.pinnedAt}, ${before.id})`))
      .orderBy(desc(messages.pinnedAt), desc(messages.id)).limit(51).all();
    const page = rows.slice(0, 50).map(({ stickerId, ...message }) => ({ ...message, ...(stickerId ? { stickerId } : {}) }));
    const last = page.at(-1);
    return { messages: page, next: rows.length > page.length && last ? { id: last.id, pinnedAt: last.pinnedAt } : null };
  }

  /** Runs in a worker thread, so access is checked again once it finishes. */
  async search(peer: Peer, { channelId, query, before }: RequestPayload<"message.search">) {
    const channel = this.hub.textChannel(peer, channelId);
    const term = query.trim();
    if (Array.from(term).length < minimumSearchLength) fail("INVALID_REQUEST");
    if (!this.persistence) return { messages: [], next: null };
    const page = await this.hub.messageSearch.run(peer.account!.id, { channelId: channel.id, term, cutoff: this.stored.cutoff(), before });
    this.hub.verify(peer);
    this.hub.textChannel(peer, channelId);
    return page;
  }

  /** A message with up to 20 neighbours on each side, oldest first. */
  context(peer: Peer, { channelId, messageId }: RequestPayload<"message.context">) {
    const channel = this.hub.textChannel(peer, channelId);
    if (!this.persistence) fail("NOT_FOUND");
    const inHistory = and(eq(messages.channelId, channel.id), gte(messages.createdAt, this.stored.cutoff()));
    const anchor = this.stored.withSender().where(and(inHistory, eq(messages.id, messageId))).get();
    if (!anchor) fail("NOT_FOUND");
    const { createdAt } = anchor.message;
    const older = this.stored.withSender().where(and(inHistory, sql`(${messages.createdAt}, ${messages.id}) < (${createdAt}, ${messageId})`))
      .orderBy(desc(messages.createdAt), desc(messages.id)).limit(20).all();
    const newer = this.stored.withSender().where(and(inHistory, sql`(${messages.createdAt}, ${messages.id}) > (${createdAt}, ${messageId})`))
      .orderBy(messages.createdAt, messages.id).limit(20).all();
    const [target, ...decorated] = this.stored.payloads([anchor, ...older, ...newer], peer.account!.id);
    const olderPayloads = decorated.slice(0, older.length);
    const newerPayloads = decorated.slice(older.length);
    const sideBudget = Math.floor((responseByteBudget - Buffer.byteLength(JSON.stringify(target))) / 2);
    return [...withinBudget(olderPayloads, sideBudget).reverse(), target!, ...withinBudget(newerPayloads, sideBudget)];
  }
}
