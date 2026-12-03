import type { CustomEmoji } from "korero-chat/source";

export const customEmojiNodeName = "customEmoji";

const uuid = /^[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}$/;
const shortcode = /:([a-z0-9_]{2,32}):/g;

export function isCustomEmojiId(value: string | null | undefined): value is string {
  return value?.length === 36 && uuid.test(value);
}

export function parseCustomReaction(value: string): string | null {
  const id = value.startsWith("custom:") ? value.slice(7) : null;
  return isCustomEmojiId(id) ? id : null;
}

export function emojiSpan(emoji: Pick<CustomEmoji, "id" | "name">) {
  return `<span data-emoji="${emoji.id}">:${emoji.name}:</span>`;
}

type EmojiReference = Pick<CustomEmoji, "id" | "kind" | "name">;

/** Converts exact `:name:` matches of server emojis into emoji spans; null when there are none. */
export function replaceTypedShortcodes(text: string, emojis: readonly EmojiReference[]) {
  if (!text.includes(":")) return null;
  let replaced = false;
  const escape = (value: string) => value.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;");
  const html: string[] = [];
  let from = 0;
  for (const match of text.matchAll(shortcode)) {
    const emoji = emojis.find(({ kind, name }) => kind === "emoji" && name === match[1]);
    if (!emoji || !isCustomEmojiId(emoji.id)) continue;
    const index = match.index;
    html.push(escape(text.slice(from, index)), emojiSpan(emoji));
    from = index + match[0].length;
    replaced = true;
  }
  if (!replaced) return null;
  // One paragraph per line, as the rich editor writes it. Emoji spans never contain a newline.
  const lines = (html.join("") + escape(text.slice(from))).split("\n");
  return { text, html: lines.map((line) => `<p>${line}</p>`).join("") };
}

type ImagePayload = { mime: string; data: string };
type CachedImage = { result: Promise<string | undefined>; size: number; retryAfter?: number };
const formats = new Set(["image/png", "image/gif", "image/webp"]);

export function createCustomEmojiImageCache(load: (id: string, origin?: string) => Promise<ImagePayload>) {
  const entries = new Map<string, CachedImage>();
  const maxEntries = 512;
  const maxEncodedBytes = 16 * 1024 * 1024;
  let bytes = 0;

  function remove(key: string) {
    const entry = entries.get(key);
    if (entry) bytes -= entry.size;
    entries.delete(key);
  }

  function trim() {
    while (entries.size > maxEntries || bytes > maxEncodedBytes) remove(entries.keys().next().value!);
  }

  function get(id: string, origin?: string) {
    if (!isCustomEmojiId(id)) return Promise.resolve(undefined);
    const key = `${origin ?? ""}/${id}`;
    const previous = entries.get(key);
    if (previous && (previous.retryAfter === undefined || previous.retryAfter > Date.now())) {
      entries.delete(key);
      entries.set(key, previous);
      return previous.result;
    }
    remove(key);
    const entry: CachedImage = { size: 0, result: Promise.resolve(undefined) };
    entry.result = Promise.resolve().then(() => load(id, origin)).then(({ mime, data }) => {
      if (!formats.has(mime) || !data || /[^A-Za-z0-9+/=]/.test(data)) throw new Error("Invalid custom emoji image");
      const source = `data:${mime};base64,${data}`;
      if (entries.get(key) === entry) {
        entry.size = source.length;
        bytes += entry.size;
        trim();
      }
      return source;
    }).catch(() => {
      entry.retryAfter = Date.now() + 30_000;
      return undefined;
    });
    entries.set(key, entry);
    trim();
    return entry.result;
  }

  return { get };
}
