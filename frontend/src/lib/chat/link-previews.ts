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
