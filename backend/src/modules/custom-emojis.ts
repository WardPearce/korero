import { and, asc, count, eq, gt, sum } from "drizzle-orm";
import type { Config } from "../config";
import type { Store } from "../database";
import { customEmojis } from "../database/schema";
import { customEmojiMaxSide, customEmojiName, customStickerMaxSide } from "../protocol";
import { fail } from "../security/errors";
import { inspectImage } from "../security/images";

export type CustomEmojiKind = "emoji" | "sticker";
export type CustomEmoji = {
  id: string; kind: CustomEmojiKind; name: string; mime: string; size: number; width: number; height: number;
  animated: boolean; createdBy: string | null; createdAt: number;
};

const summary = {
  id: customEmojis.id, kind: customEmojis.kind, name: customEmojis.name, mime: customEmojis.mime, size: customEmojis.size,
  width: customEmojis.width, height: customEmojis.height, animated: customEmojis.animated, createdBy: customEmojis.createdBy,
  createdAt: customEmojis.createdAt,
};

/** The server's library of custom emojis and stickers, bounded by a total byte budget and an item count. */
export class CustomEmojis {
  constructor(private readonly db: Store, private readonly limits: Config["limits"]) {}

  list(): CustomEmoji[] {
    return this.db.select(summary).from(customEmojis).orderBy(asc(customEmojis.kind), asc(customEmojis.name)).all();
  }

  /** Up to `limit` items ordered by ID, after the ID `after`. `next` is set when more remain. */
  page(after: string | undefined, limit: number): { customEmojis: CustomEmoji[]; next?: string } {
    const rows = this.db.select(summary).from(customEmojis).where(after ? gt(customEmojis.id, after) : undefined)
      .orderBy(asc(customEmojis.id)).limit(limit + 1).all();
    const page = rows.slice(0, limit);
    return { customEmojis: page, ...rows.length > limit ? { next: page.at(-1)!.id } : {} };
  }

  get(id: string): CustomEmoji | undefined {
    return this.db.select(summary).from(customEmojis).where(eq(customEmojis.id, id)).get();
  }

  image(id: string) {
    const row = this.db.select({ mime: customEmojis.mime, data: customEmojis.data }).from(customEmojis).where(eq(customEmojis.id, id)).get();
    return row ? { mime: row.mime, data: row.data.toString("base64") } : fail("NOT_FOUND");
  }

  usage() {
    const row = this.db.select({ used: sum(customEmojis.size), count: count() }).from(customEmojis).get();
    return { used: Number(row?.used ?? 0), count: row?.count ?? 0 };
  }

  create(actorId: string, input: { kind: CustomEmojiKind; name: string; data: string }): CustomEmoji {
    if (!customEmojiName.test(input.name)) fail("INVALID_REQUEST");
    const bytes = Buffer.from(input.data, "base64");
    if (!bytes.length || bytes.toString("base64") !== input.data) fail("INVALID_REQUEST");
    const sticker = input.kind === "sticker";
    if (bytes.length > (sticker ? this.limits.custom_sticker_bytes : this.limits.custom_emoji_bytes)) fail("INVALID_REQUEST");
    const info = inspectImage(bytes);
    const side = sticker ? customStickerMaxSide : customEmojiMaxSide;
    if (!info || info.width > side || info.height > side) fail("INVALID_REQUEST");
    return this.db.transaction((tx) => {
      const total = tx.select({ used: sum(customEmojis.size), count: count() }).from(customEmojis).get();
      if ((total?.count ?? 0) >= this.limits.custom_emoji_count ||
          Number(total?.used ?? 0) + bytes.length > this.limits.stored_custom_emoji_bytes) fail("LIMIT");
      if (tx.select({ id: customEmojis.id }).from(customEmojis)
        .where(and(eq(customEmojis.kind, input.kind), eq(customEmojis.name, input.name))).get()) fail("CONFLICT");
      return tx.insert(customEmojis).values({ id: crypto.randomUUID(), kind: input.kind, name: input.name, mime: info.mime, size: bytes.length,
        width: info.width, height: info.height, animated: info.animated, data: bytes, createdBy: actorId, createdAt: Date.now() })
        .returning(summary).get();
    }, { behavior: "immediate" });
  }

  rename(id: string, name: string): CustomEmoji {
    if (!customEmojiName.test(name)) fail("INVALID_REQUEST");
    return this.db.transaction((tx) => {
      const current = tx.select(summary).from(customEmojis).where(eq(customEmojis.id, id)).get() ?? fail("NOT_FOUND");
      if (current.name === name) return current;
      if (tx.select({ id: customEmojis.id }).from(customEmojis)
        .where(and(eq(customEmojis.kind, current.kind), eq(customEmojis.name, name))).get()) fail("CONFLICT");
      return tx.update(customEmojis).set({ name }).where(eq(customEmojis.id, id)).returning(summary).get();
    }, { behavior: "immediate" });
  }

  remove(id: string): CustomEmoji {
    return this.db.delete(customEmojis).where(eq(customEmojis.id, id)).returning(summary).get() ?? fail("NOT_FOUND");
  }
}
