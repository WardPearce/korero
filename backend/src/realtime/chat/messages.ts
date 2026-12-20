import { and, count, eq, gte, inArray, isNull, sql } from "drizzle-orm";
import { randomUUID } from "node:crypto";
import { audit, roleIds, type Role } from "../../database";
import { accounts, attachments, messageMentions, messageReactions, messages } from "../../database/schema";
import { isBanned, type Account } from "../../modules/auth";
import { attachmentUsage } from "../../modules/message-storage";
import { customReaction } from "../../protocol";
import { fail, ProtocolError, RateLimit } from "../../security/errors";
import { sanitizeChatHtmlFor } from "../../security/html";
import { maxReactionEmoji, replyPreviewLength } from "../constants";
import { isEmoji } from "../emoji";
import type { Hub } from "../hub";
import type { AttachmentData, Channel, Mentions, Peer, ReplyPreview, RequestPayload } from "../types";
import { messagePayload, type StoredMessages } from "./payloads";

type NewMessage = { channelId: string; text: string; html?: string; replyTo?: string;
  mentions?: { accounts?: string[]; roles?: string[] }; stickerId?: string };

/** Sending, editing, deleting, pinning and reacting to channel messages, and typing indicators. */
export class ChatMessages {
  private readonly typingRate = new RateLimit(40);

  constructor(private readonly hub: Hub, private readonly stored: StoredMessages) {}

  private get persistence() { return this.hub.config.messaging.persistence; }

  /** Stores the message, or keeps it in memory when history is off, and sends it to the channel. */
  send(peer: Peer, payload: NewMessage, files: AttachmentData[] = []) {
    const { hub } = this;
    const { config } = hub;
    const { id: senderId, displayName: senderName } = peer.account!;
    hub.messageRate.take(senderId);
    const channel = hub.textChannel(peer, payload.channelId);
    const { stickerId } = payload;
    if (payload.text.length > config.messaging.max_length || (!stickerId && !files.length && !payload.text.trim())) fail("INVALID_REQUEST");
    // A sticker is sent on its own.
    if (stickerId && (files.length || payload.text.trim() || payload.html || payload.mentions?.accounts?.length ||
        payload.mentions?.roles?.length || hub.customEmojis.get(stickerId)?.kind !== "sticker")) fail("INVALID_REQUEST");
    const replyTo = payload.replyTo ? this.replyTarget(channel, payload.replyTo) : undefined;
    const mentions = this.validMentions(payload.mentions);
    const message = { id: randomUUID(), channelId: channel.id, recipientId: null, senderId, createdAt: Date.now(), editedAt: null, text: stickerId ? "" : payload.text,
      html: payload.text.trim() && payload.html ? sanitizeChatHtmlFor(payload.text, payload.html) : null, pinnedAt: null, replyToId: replyTo?.id ?? null, stickerId: stickerId ?? null };
    const preview: ReplyPreview = { id: message.id, senderId, senderName, text: message.text.slice(0, replyPreviewLength), ...(stickerId ? { stickerId } : {}),
      ...(files[0] ? { attachmentName: files[0].name } : {}) };
    if (this.persistence) {
      const fileBytes = files.reduce((total, { size }) => total + size, 0);
      hub.messageStorage.write((tx) => {
        if (files.length) {
          const used = attachmentUsage(tx, senderId);
          if (used.total + fileBytes > config.limits.stored_attachment_bytes) fail("LIMIT");
          if (used.account + fileBytes > config.limits.stored_attachment_bytes_per_account) fail("LIMIT");
        }
        tx.insert(messages).values(message).run();
        if (files.length) tx.insert(attachments).values(files.map((file, position) => ({ messageId: message.id, position, ...file }))).run();
        const mentionRows = this.mentionRows(message.id, mentions);
        if (mentionRows.length) tx.insert(messageMentions).values(mentionRows).run();
      });
    } else {
      const reference = { id: message.id, channelId: channel.id, senderId, recipientId: null, preview, stickerId };
      if (files.length) hub.liveAttachments.add(reference, files, message.createdAt, hub.settings.maxAttachmentBytes);
      else hub.liveText.add(reference);
    }
    const event = messagePayload(message, senderName, files.map(({ name, size }) => ({ name, size })), { replyTo, mentions });
    hub.connections.broadcast(hub.chatAudience(channel), "message.created", event);
    this.notifyMentions(channel, message, senderName, mentions);
    return { messageId: message.id };
  }

  /** Only the sender may edit, and only the text: files and stickers stay as sent. */
  edit(peer: Peer, actor: Account, { messageId, text, html, mentions: mentioned }: RequestPayload<"message.edit">) {
    const { hub } = this;
    hub.messageRate.take(actor.id);
    const mentions = mentioned && this.validMentions(mentioned);
    const attachment = hub.liveAttachments.get(messageId);
    const live = attachment?.message ?? hub.liveText.get(messageId);
    const stored = this.persistence ? hub.db.select().from(messages).where(eq(messages.id, messageId)).get() : undefined;
    const message = live ?? stored ?? fail("NOT_FOUND");
    if (!message.channelId || message.senderId !== actor.id) fail("NOT_FOUND");
    const channel = hub.textChannel(peer, message.channelId);
    if (message.stickerId) fail("INVALID_REQUEST");
    const hasFile = Boolean(attachment) || Boolean(stored &&
      hub.db.select({ id: attachments.messageId }).from(attachments).where(eq(attachments.messageId, messageId)).get());
    if (text.length > hub.config.messaging.max_length || (!hasFile && !text.trim())) fail("INVALID_REQUEST");
    const edited = { text, html: text.trim() && html ? sanitizeChatHtmlFor(text, html) : null, editedAt: Date.now() };
    if (stored) {
      hub.messageStorage.write((tx) => {
        tx.update(messages).set(edited).where(eq(messages.id, messageId)).run();
        if (!mentions) return;
        tx.delete(messageMentions).where(eq(messageMentions.messageId, messageId)).run();
        const mentionRows = this.mentionRows(messageId, mentions);
        if (mentionRows.length) tx.insert(messageMentions).values(mentionRows).run();
      });
    }
    if (live?.preview) live.preview = { ...live.preview, text: text.slice(0, replyPreviewLength) };
    hub.connections.broadcast(hub.chatAudience(channel), "message.edited", {
      messageId, ...(stored ? { channelId: channel.id } : {}), text: edited.text, html: edited.html ?? undefined, editedAt: edited.editedAt,
      ...(mentions ? { mentions } : {}) });
  }

  /** Senders may delete their own messages; deleting others' needs `deleteChannels` in the channel. */
  delete(peer: Peer, actor: Account, messageId: string) {
    const { hub } = this;
    const attachment = hub.liveAttachments.get(messageId);
    const live = attachment?.message ?? hub.liveText.get(messageId);
    const message = live ?? hub.db.select().from(messages).where(eq(messages.id, messageId)).get() ?? fail("NOT_FOUND");
    if (message.channelId) {
      const channel = hub.catalog.find(message.channelId);
      if (!hub.canJoin(peer, channel) || (peer.channelId !== channel.id && !hub.canChat(peer, channel))) fail("NOT_FOUND");
      if (message.senderId !== actor.id) hub.permissions.require(actor, "deleteChannels", channel);
    } else if (message.senderId !== actor.id) fail("NOT_FOUND");
    hub.db.transaction((tx) => {
      if (!live) tx.delete(messages).where(eq(messages.id, message.id)).run();
      audit(tx, actor.id, "message.deleted", message.id);
    }, { behavior: "immediate" });
    if (attachment) hub.liveAttachments.remove(message.id);
    else hub.liveText.delete(message.id);
    const event = { messageId: message.id, ...(!live && message.channelId ? { channelId: message.channelId } : {}) };
    const { connections } = hub;
    if (message.channelId) {
      const channel = hub.catalog.find(message.channelId);
      connections.broadcast(new Set([...(connections.memberships.get(channel.id) ?? []), ...hub.chatAudience(channel)]), "message.deleted", event);
    } else {
      connections.broadcast(new Set([...connections.ofAccount(message.senderId), ...connections.ofAccount(message.recipientId!)]),
        "message.deleted", event);
    }
  }

  setPin(peer: Peer, { channelId, messageId, pinned }: RequestPayload<"message.pin">) {
    const { hub } = this;
    const channel = hub.textChannel(peer, channelId);
    hub.permissions.require(peer.account!, "pinMessages", channel);
    if (!this.persistence) fail("CONFLICT");
    const pinnedAt = hub.db.transaction((tx) => {
      const message = tx.select({ pinnedAt: messages.pinnedAt }).from(messages).where(and(eq(messages.id, messageId),
        eq(messages.channelId, channel.id), gte(messages.createdAt, this.stored.cutoff()))).get();
      if (!message) fail("NOT_FOUND");
      if (Boolean(message.pinnedAt) === pinned) return undefined;
      const pinnedAt = pinned ? Date.now() : null;
      tx.update(messages).set({ pinnedAt }).where(eq(messages.id, messageId)).run();
      return pinnedAt;
    }, { behavior: "immediate" });
    if (pinnedAt !== undefined) hub.connections.broadcast(hub.chatAudience(channel), "message.pinChanged", { channelId, messageId, pinnedAt });
    return {};
  }

  /** Adds or removes the reader's reaction: one emoji, or a custom emoji as `custom:<id>`. */
  react(peer: Peer, { channelId, messageId, emoji, reacted }: RequestPayload<"message.react">) {
    const { hub } = this;
    const channel = hub.textChannel(peer, channelId);
    const accountId = peer.account!.id;
    hub.messageRate.take(accountId);
    if (!this.persistence) fail("CONFLICT");
    const custom = customReaction.test(emoji);
    if (!custom && !isEmoji(emoji)) fail("INVALID_REQUEST");
    const total = hub.db.transaction((tx) => {
      const message = tx.select({ id: messages.id }).from(messages).where(and(eq(messages.id, messageId),
        eq(messages.channelId, channel.id), gte(messages.createdAt, this.stored.cutoff()))).get();
      if (!message) fail("NOT_FOUND");
      const forEmoji = and(eq(messageReactions.messageId, messageId), eq(messageReactions.emoji, emoji));
      const mine = tx.select({ emoji: messageReactions.emoji }).from(messageReactions)
        .where(and(forEmoji, eq(messageReactions.accountId, accountId))).get();
      if (Boolean(mine) === reacted) return undefined;
      if (reacted) {
        if (custom && hub.customEmojis.get(emoji.slice("custom:".length))?.kind !== "emoji") fail("INVALID_REQUEST");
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
      hub.connections.broadcast(hub.chatAudience(channel), "message.reactionsChanged", { channelId, messageId, emoji, count: total, accountId, reacted });
    }
    return {};
  }

  /** Tells a channel's readers, or one account's devices, that the actor is typing. */
  typing(peer: Peer, actor: Account, payload: RequestPayload<"chat.typing">) {
    const { hub } = this;
    this.typingRate.take(actor.id);
    if ("channelId" in payload) {
      const channel = hub.catalog.find(payload.channelId);
      if (!hub.canChat(peer, channel)) fail("FORBIDDEN");
      hub.connections.broadcast(hub.chatAudience(channel).filter((reader) => reader.account?.id !== actor.id), "chat.typing",
        { channelId: channel.id, accountId: actor.id, displayName: actor.displayName });
      return {};
    }
    hub.permissions.require(actor, "sendDirectMessages");
    if (actor.id === payload.accountId) fail("INVALID_REQUEST");
    if (!isBanned(hub.db, payload.accountId) && !hub.directMessages.blocksDelivery(actor.id, payload.accountId)) {
      hub.connections.broadcast(hub.activeDevices(payload.accountId), "chat.typing", { accountId: actor.id, displayName: actor.displayName });
    }
    return {};
  }

  /** Resolves the message a new reply answers, which must still be readable in the same channel. */
  private replyTarget(channel: Channel, messageId: string): ReplyPreview {
    if (this.persistence) return this.stored.replyPreview(channel.id, messageId) ?? fail("INVALID_REQUEST");
    const live = this.hub.liveAttachments.get(messageId)?.message ?? this.hub.liveText.get(messageId);
    if (!live?.preview || live.channelId !== channel.id) fail("INVALID_REQUEST");
    return live.preview;
  }

  /** Deduplicates and checks mentions: accounts must exist and roles must be mentionable. */
  private validMentions(mentions: { accounts?: string[]; roles?: string[] } | undefined): Mentions {
    const accountIds = [...new Set(mentions?.accounts ?? [])];
    const roles = [...new Set(mentions?.roles ?? [])] as Role[];
    if (roles.some((role) => role === roleIds.Owner || !this.hub.permissions.isMentionable(role))) fail("INVALID_REQUEST");
    if (accountIds.length) {
      const { total } = this.hub.db.select({ total: count() }).from(accounts)
        .where(and(inArray(accounts.id, accountIds), isNull(accounts.deletedAt))).get()!;
      if (total !== accountIds.length) fail("INVALID_REQUEST");
    }
    return { accounts: accountIds, roles };
  }

  private mentionRows(messageId: string, { accounts: accountIds, roles }: Mentions) {
    return [...accountIds.map((target) => ({ messageId, kind: "account" as const, target })),
      ...roles.map((target) => ({ messageId, kind: "role" as const, target }))];
  }

  /** Notifies mentioned readers wherever they are, since chat events only reach a channel's audience. */
  private notifyMentions(channel: Channel, message: { id: string; senderId: string; text: string }, senderName: string, mentions: Mentions) {
    if (!mentions.accounts.length && !mentions.roles.length) return;
    const accountIds = new Set(mentions.accounts);
    const roles = new Set(mentions.roles);
    const recipients = this.hub.connections.everyone().filter((peer) => {
      const account = peer.account!;
      return account.id !== message.senderId && (accountIds.has(account.id) || account.roles.some((role) => roles.has(role))) &&
        this.hub.canChat(peer, channel);
    });
    this.hub.connections.broadcast(recipients, "message.mentioned", { channelId: channel.id, messageId: message.id, senderId: message.senderId,
      senderName, text: message.text.slice(0, replyPreviewLength) });
  }
}
