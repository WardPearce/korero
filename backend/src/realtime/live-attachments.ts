import { liveMessageLifetime } from "../modules/live-message-index";
import { fail } from "../security/errors";
import { liveAttachmentLimit, liveAttachmentLimitPerAccount } from "./constants";
import type { AttachmentData, LiveAttachment, MessageReference } from "./types";

/**
 * Files sent in channels without stored history. They live in memory for an hour, within a
 * server-wide and a per-account byte budget.
 */
export class LiveAttachments {
  private readonly entries = new Map<string, LiveAttachment>();
  private readonly bytesByAccount = new Map<string, number>();
  private bytes = 0;

  /** The message's files, unless they have expired. */
  get(messageId: string) {
    const entry = this.entries.get(messageId);
    if (entry && entry.expiresAt > Date.now()) return entry;
  }

  /** Keeps a message's files, or fails with `LIMIT` when they do not fit the budgets. */
  add(message: MessageReference, files: AttachmentData[], createdAt: number, maxAttachmentBytes: number) {
    const size = files.reduce((total, file) => total + file.size, 0);
    const usedByAccount = this.bytesByAccount.get(message.senderId) ?? 0;
    if (this.bytes + size > Math.max(liveAttachmentLimit, maxAttachmentBytes * 4) ||
        usedByAccount + size > Math.max(liveAttachmentLimitPerAccount, maxAttachmentBytes)) {
      fail("LIMIT");
    }
    this.entries.set(message.id, { message, files, size, expiresAt: createdAt + liveMessageLifetime });
    this.bytes += size;
    this.bytesByAccount.set(message.senderId, usedByAccount + size);
  }

  remove(messageId: string) {
    const entry = this.entries.get(messageId);
    if (!entry) return;
    this.bytes -= entry.size;
    const { senderId } = entry.message;
    const remaining = this.bytesByAccount.get(senderId)! - entry.size;
    if (remaining) this.bytesByAccount.set(senderId, remaining);
    else this.bytesByAccount.delete(senderId);
    this.entries.delete(messageId);
  }

  removeSender(senderId: string) {
    for (const [messageId, entry] of this.entries) {
      if (entry.message.senderId === senderId) this.remove(messageId);
    }
  }

  removeChannel(channelId: string) {
    for (const [messageId, entry] of this.entries) {
      if (entry.message.channelId === channelId) this.remove(messageId);
    }
  }

  prune(now: number) {
    for (const [messageId, entry] of this.entries) {
      if (entry.expiresAt <= now) this.remove(messageId);
    }
  }
}
