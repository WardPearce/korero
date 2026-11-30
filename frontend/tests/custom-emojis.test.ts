import { expect, test } from "bun:test";
import { createCustomEmojiImageCache, emojiSpan, parseCustomReaction, replaceTypedShortcodes } from "../src/lib/chat/custom-emojis";

const id = "84b82765-6442-4d83-b045-98d866249bd4";

test("custom emoji markup and reactions reference the same UUID", () => {
  expect(emojiSpan({ id, name: "party" })).toBe(`<span data-emoji="${id}">:party:</span>`);
  expect(parseCustomReaction(`custom:${id}`)).toBe(id);
  expect(parseCustomReaction("😀")).toBeNull();
  expect(parseCustomReaction("custom:------------------------------------")).toBeNull();
});

test("matching shortcodes become emoji references and surrounding text stays escaped", () => {
  expect(replaceTypedShortcodes("hi <b> :party: :nope: :cake:", [
    { id, kind: "emoji", name: "party" }, { id, kind: "sticker", name: "cake" },
  ])).toEqual({ text: "hi <b> :party: :nope: :cake:",
    html: `<p>hi &lt;b&gt; <span data-emoji="${id}">:party:</span> :nope: :cake:</p>` });
  expect(replaceTypedShortcodes("first\n\n:party:", [{ id, kind: "emoji", name: "party" }])?.html)
    .toBe(`<p>first</p><p></p><p><span data-emoji="${id}">:party:</span></p>`);
  expect(replaceTypedShortcodes("hi :nope:", [])).toBeNull();
});

test("image cache deduplicates concurrent loads and keeps GIFs as GIFs", async () => {
  let loads = 0;
  const cache = createCustomEmojiImageCache(async () => {
    loads++;
    return { mime: "image/gif", data: "R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7" };
  });
  const [first, second] = await Promise.all([cache.get(id), cache.get(id)]);
  expect(first).toStartWith("data:image/gif;base64,");
  expect(second).toBe(first);
  expect(loads).toBe(1);
});

test("image cache holds a brief failure and accepts only supported image types", async () => {
  let loads = 0;
  const cache = createCustomEmojiImageCache(async () => {
    loads++;
    return { mime: "image/svg+xml", data: "AAAA" };
  });
  expect(await cache.get(id)).toBeUndefined();
  expect(await cache.get(id)).toBeUndefined();
  expect(loads).toBe(1);
});
