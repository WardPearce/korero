import type { LinkPreview } from "korero-chat/source";
import { apiFor } from "../connection/client";
import { PreviewRequests } from "./preview-requests";

export type { LinkPreview };

const cacheLimit = 300;
const cache = new Map<string, Promise<LinkPreview | null>>();
const previewRequests = new PreviewRequests(2);
const imageRequests = new PreviewRequests(4);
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
  const request = previewRequests.run(origin, async () => {
    if (disabled.has(origin)) return null;
    const { data, error } = await apiFor(origin).chat.linkPreview.get({ query: { url } });
    if (error?.status === 404) disabled.add(origin);
    if (error) throw error;
    return data?.preview ?? null;
  }).catch(() => {
    if (cache.get(key) === request) cache.delete(key);
    return null;
  });
  while (cache.size >= cacheLimit) cache.delete(cache.keys().next().value!);
  cache.set(key, request);
  return request;
}

type CachedImage = { result: Promise<string | undefined>; size: number; retryAfter?: number };
const imageFormats = new Set(["image/png", "image/jpeg", "image/gif", "image/webp", "image/avif"]);
const imageCache = new Map<string, CachedImage>();
const imageCacheLimit = 300;
const imageCacheBytes = 48 * 1024 * 1024;
let cachedImageBytes = 0;

function forgetImage(key: string) {
  const entry = imageCache.get(key);
  if (entry) cachedImageBytes -= entry.size;
  imageCache.delete(key);
}

/**
 * Loads a preview image through the server as a data URL, so the image's host never sees the reader's address.
 * Resolves to undefined when the server cannot fetch it; a later render can retry after 30 seconds.
 */
export function previewImage(origin: string, url: string): Promise<string | undefined> {
  if (!origin) return Promise.resolve(undefined);
  const key = `${origin} ${url}`;
  const cached = imageCache.get(key);
  if (cached && (cached.retryAfter === undefined || cached.retryAfter > Date.now())) {
    imageCache.delete(key);
    imageCache.set(key, cached);
    return cached.result;
  }
  forgetImage(key);
  const entry: CachedImage = { size: 0, result: Promise.resolve(undefined) };
  entry.result = imageRequests.run(origin, async () => {
    const { data, error } = await apiFor(origin).chat.linkPreview.image.get({ query: { url } });
    if (error || !data || !imageFormats.has(data.mime) || !data.data || /[^A-Za-z0-9+/=]/.test(data.data)) throw new Error("Preview image unavailable");
    const source = `data:${data.mime};base64,${data.data}`;
    if (imageCache.get(key) === entry) {
      entry.size = source.length;
      cachedImageBytes += entry.size;
      while (cachedImageBytes > imageCacheBytes && imageCache.size > 1) forgetImage(imageCache.keys().next().value!);
    }
    return source;
  }).catch(() => {
    entry.retryAfter = Date.now() + 30_000;
    return undefined;
  });
  while (imageCache.size >= imageCacheLimit) forgetImage(imageCache.keys().next().value!);
  imageCache.set(key, entry);
  return entry.result;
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
