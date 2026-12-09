import { and, eq, inArray, isNotNull, lt, sum } from "drizzle-orm";
import type { Config } from "../config";
import type { Queries, Store } from "../database";
import { attachments, directAttachments, directMessages, messages, storedMessageUsage } from "../database/schema";
import { bytesPerMiB } from "../protocol";
import { fail } from "../security/errors";

const rowsPerSweep = 1000;
/** Each sweep deletes at least one message or file, then stops once it has freed this much. */
const attachmentBytesPerSweep = 32 * bytesPerMiB;

/** Bytes of stored channel and direct message files, in total and sent by `senderId`. */
export function attachmentUsage(db: Queries, senderId: string) {
  const total = (size: unknown) => Number(size ?? 0);
  return {
    total: total(db.select({ size: sum(attachments.size) }).from(attachments).get()?.size) +
      total(db.select({ size: sum(directAttachments.size) }).from(directAttachments).get()?.size),
    account: total(db.select({ size: sum(attachments.size) }).from(messages)
      .innerJoin(attachments, eq(attachments.messageId, messages.id)).where(eq(messages.senderId, senderId)).get()?.size) +
      total(db.select({ size: sum(directAttachments.size) }).from(directAttachments).where(eq(directAttachments.senderId, senderId)).get()?.size),
  };
}

export class MessageStorage {
  constructor(private readonly db: Store, private readonly config: Config["messaging"]) {}

  write<T>(run: (tx: Queries) => T) {
    return this.db.transaction((tx) => {
      const usage = () => tx.select({ bytes: storedMessageUsage.bytes }).from(storedMessageUsage).get()!.bytes;
      // Databases already over budget can still accept edits that do not increase usage.
      const limit = Math.max(this.config.stored_message_bytes, usage());
      const result = run(tx);
      if (usage() > limit) fail("LIMIT");
      return result;
    }, { behavior: "immediate" });
  }

  channelCutoff(now = Date.now()) {
    return now - this.config.retention_hours * 3600000;
  }

  directCutoff(now = Date.now()) {
    const { persistence, retention_hours, offline_delivery_hours } = this.config;
    return now - (persistence ? retention_hours : offline_delivery_hours) * 3600000;
  }

  prune(now: number) {
    const expired = this.db.select({ id: messages.id, size: sum(attachments.size).mapWith(Number) }).from(messages)
      .leftJoin(attachments, eq(attachments.messageId, messages.id))
      .where(lt(messages.createdAt, this.channelCutoff(now))).groupBy(messages.id).orderBy(messages.createdAt).limit(rowsPerSweep).all();
    const ids: string[] = [];
    let attachmentBytes = 0;
    for (const { id, size } of expired) {
      attachmentBytes += size ?? 0;
      if (ids.length && attachmentBytes > attachmentBytesPerSweep) break;
      ids.push(id);
    }
    if (ids.length) this.db.delete(messages).where(inArray(messages.id, ids)).run();

    const files = this.db.select({ messageId: directAttachments.messageId, position: directAttachments.position, size: directAttachments.size })
      .from(directAttachments).where(lt(directAttachments.createdAt, this.directCutoff(now)))
      .orderBy(directAttachments.createdAt).limit(rowsPerSweep).all();
    let fileBytes = 0;
    for (const [index, file] of files.entries()) {
      fileBytes += file.size;
      if (index && fileBytes > attachmentBytesPerSweep) break;
      this.db.delete(directAttachments)
        .where(and(eq(directAttachments.messageId, file.messageId), eq(directAttachments.position, file.position))).run();
    }

    const { id, createdAt, deliveredAt } = directMessages;
    const stale = this.db.select({ id }).from(directMessages)
      .where(lt(createdAt, this.directCutoff(now))).orderBy(createdAt).limit(rowsPerSweep);
    this.db.delete(directMessages).where(inArray(id, stale)).run();
    if (!this.config.persistence) {
      const delivered = this.db.select({ id }).from(directMessages)
        .where(isNotNull(deliveredAt)).orderBy(deliveredAt).limit(rowsPerSweep);
      this.db.delete(directMessages).where(inArray(id, delivered)).run();
    }
  }
}
