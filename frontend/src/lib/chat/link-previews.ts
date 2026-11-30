import type { LinkPreview } from "korero-chat/source";
import { apiFor } from "../connection/client";

export type { LinkPreview };

const cacheLimit = 300;
const cache = new Map<string, Promise<LinkPreview | null>>();
/** Servers that turned link previews off; asked again after a reload. */
const disabled = new Set<string>();

/** Fetches a link's card through the server, sharing one request per URL. Resolves to null when there is nothing to show. */
export function linkPreview(origin: string, url: string): Promise<LinkPreview | null> {
  if (!origin || disabled.has(origin)) return Promise.resolve(null);
  const key = `${origin} ${url}`;
  const cached = cache.get(key);
  if (cached) {
    cache.delete(key);
    cache.set(key, cached);
    return cached;
  }
  const request = apiFor(origin).chat.linkPreview.get({ query: { url } }).then(({ data, error }) => {
    if (error) {
      if (error.status === 404) disabled.add(origin);
      // Leave rate-limited and failed lookups uncached so a later render can retry.
      cache.delete(key);
      return null;
    }
    return data?.preview ?? null;
  }, () => {
    cache.delete(key);
    return null;
  });
  while (cache.size >= cacheLimit) cache.delete(cache.keys().next().value!);
  cache.set(key, request);
  return request;
}

export type { LinkPreviewMedia, LinkPreviewPost } from "korero-chat/source";

/** A post's reply, repost or like count, shortened as 1.2K and the like. */
export function compactCount(value: number, locale: string) {
  return new Intl.NumberFormat(locale, { notation: "compact", maximumFractionDigits: 1 }).format(value);
}

/** Unix seconds for a preview's ISO date, or undefined when it has none. */
export function previewSeconds(iso: string | null | undefined) {
  const time = iso ? Date.parse(iso) : NaN;
  return Number.isFinite(time) ? Math.floor(time / 1000) : undefined;
}
