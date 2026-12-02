import { lookup as dnsLookup, type LookupAddress } from "node:dns";
import { request as httpRequest, type IncomingMessage } from "node:http";
import { request as httpsRequest } from "node:https";
import { isIP } from "node:net";
import { fail } from "../../security/errors";
import { isPublicAddress, previewableUrl } from "./addresses";
import { empty, parsePost, parsePreview, postPreview, record, xPostId } from "./parse";
import type { LinkPreview } from "./types";

export { isPublicAddress, maxPreviewUrlLength, previewableUrl } from "./addresses";
export { parsePost, parsePreview, xPostId } from "./parse";
export type { LinkPreview, LinkPreviewMedia, LinkPreviewPost } from "./types";

/** Where X post links are read from when `messaging.x_post_previews` is on. */
export const fxTwitterApi = "https://api.fxtwitter.com";
const maxRedirects = 3;
const timeoutMs = 5000;
const maxHtmlBytes = 512 * 1024;
const maxJsonBytes = 256 * 1024;
const cacheEntries = 1024;
const cacheMs = 60 * 60_000;
const failureCacheMs = 10 * 60_000;
const maxConcurrent = 8;
const userAgent = "Mozilla/5.0 (compatible; KoreroLinkPreview/1.0; +https://korero.chat)";

type Lookup = (hostname: string, options: { all: true }, callback: (error: NodeJS.ErrnoException | null, addresses: LookupAddress[]) => void) => void;

export class LinkPreviews {
  private readonly cache = new Map<string, { expires: number; preview: Promise<LinkPreview | null> }>();
  private active = 0;
  private readonly allowAddress: (address: string) => boolean;
  private readonly lookup: Lookup;
  private readonly ports: readonly string[];
  private readonly xApi: string | undefined;

  /**
   * `xApi` is the base URL of an FxTwitter-compatible API that X post links are read from; without it they are
   * previewed as pages. `allowAddress`, `lookup` and `ports` exist for tests, which serve pages from loopback on a random port.
   */
  constructor(readonly enabled: boolean, options: {
    xApi?: string; allowAddress?: (address: string) => boolean; lookup?: Lookup; ports?: string[];
  } = {}) {
    this.xApi = options.xApi?.replace(/\/+$/, "");
    this.allowAddress = options.allowAddress ?? isPublicAddress;
    this.ports = options.ports ?? [];
    this.lookup = options.lookup ?? ((hostname, lookupOptions, callback) => dnsLookup(hostname, lookupOptions, callback));
  }

  /** Resolves to null when the page has nothing to show or cannot be fetched. */
  preview(value: string): Promise<LinkPreview | null> {
    if (!this.enabled) fail("NOT_FOUND");
    const url = previewableUrl(value, this.ports) ?? fail("INVALID_REQUEST");
    const now = Date.now();
    const cached = this.cache.get(url.href);
    if (cached && cached.expires > now) {
      this.cache.delete(url.href);
      this.cache.set(url.href, cached);
      return cached.preview;
    }
    if (this.active >= maxConcurrent) fail("RATE_LIMITED");
    this.active++;
    const entry = { expires: now + cacheMs, preview: Promise.resolve<LinkPreview | null>(null) };
    entry.preview = this.fetchPreview(url).catch(() => null).then((preview) => {
      if (!preview) entry.expires = Date.now() + failureCacheMs;
      return preview;
    }).finally(() => { this.active--; });
    this.cache.delete(url.href);
    while (this.cache.size >= cacheEntries) this.cache.delete(this.cache.keys().next().value!);
    this.cache.set(url.href, entry);
    return entry.preview;
  }

  private async fetchPreview(start: URL) {
    const deadline = AbortSignal.timeout(timeoutMs);
    const postId = this.xApi ? xPostId(start) : undefined;
    if (postId) {
      // X shows little to page fetchers, so the page is only read when the API has nothing.
      const post = await this.fetchPost(postId, deadline).catch(() => null);
      if (post) return postPreview(post);
    }
    let url = start;
    for (let redirect = 0; ; redirect++) {
      const response = await this.get(url, deadline);
      const status = response.statusCode ?? 0;
      if (status >= 300 && status < 400 && response.headers.location) {
        response.destroy();
        const next = redirect < maxRedirects ? previewableUrl(new URL(response.headers.location, url).href, this.ports) : undefined;
        if (!next) return null;
        url = next;
        continue;
      }
      if (status !== 200) {
        response.destroy();
        return null;
      }
      const type = (response.headers["content-type"] ?? "").split(";", 1)[0]!.trim().toLowerCase();
      if (/^(image\/(?:png|jpeg|gif|webp|avif))$/.test(type) || /^video\/(?:mp4|webm|ogg)$/.test(type)) {
        response.destroy();
        return { ...empty, url: url.href, kind: type.startsWith("image/") ? "image" : "video" } satisfies LinkPreview;
      }
      if (type !== "text/html" && type !== "application/xhtml+xml") {
        response.destroy();
        return null;
      }
      const html = await readBody(response, deadline, maxHtmlBytes, true);
      const preview = await parsePreview(html, url);
      return preview.title || preview.description || preview.image ? preview : null;
    }
  }

  private async fetchPost(id: string, signal: AbortSignal) {
    const response = await this.get(new URL(`${this.xApi}/status/${id}`), signal, "application/json");
    const type = (response.headers["content-type"] ?? "").split(";", 1)[0]!.trim().toLowerCase();
    if (response.statusCode !== 200 || type !== "application/json") {
      response.destroy();
      return null;
    }
    const body = await readBody(response, signal, maxJsonBytes, false);
    return parsePost(record(JSON.parse(body))?.tweet);
  }

  private get(url: URL, signal: AbortSignal, accept = "text/html,application/xhtml+xml;q=0.9,*/*;q=0.1") {
    const host = url.hostname.replace(/^\[|\]$/g, "");
    if (isIP(host) && !this.allowAddress(host)) return Promise.reject(new Error("Blocked address"));
    // Checking addresses inside the socket's lookup means the address that is checked is the one that is
    // connected to, so a DNS answer cannot change between the check and the request.
    const lookup = (hostname: string, options: object, callback: (...args: unknown[]) => void) => {
      this.lookup(hostname, { all: true }, (error, addresses) => {
        if (error) return callback(error);
        const allowed = addresses.filter(({ address }) => this.allowAddress(address));
        if (!allowed.length || allowed.length !== addresses.length) return callback(new Error("Blocked address"));
        if ((options as { all?: boolean }).all) return callback(null, allowed);
        callback(null, allowed[0]!.address, allowed[0]!.family);
      });
    };
    return new Promise<IncomingMessage>((resolve, reject) => {
      const request = (url.protocol === "https:" ? httpsRequest : httpRequest)(url, {
        method: "GET",
        signal,
        lookup: lookup as never,
        headers: { "user-agent": userAgent, accept, "accept-language": "en" },
      }, (response) => {
        const remote = response.socket?.remoteAddress;
        if (remote && !this.allowAddress(remote)) {
          response.destroy();
          reject(new Error("Blocked address"));
          return;
        }
        resolve(response);
      });
      request.on("error", reject);
      request.end();
    });
  }
}

/** Reads the body up to `limit` bytes, or for HTML only until its head ends. A JSON body over the limit fails to parse. */
async function readBody(response: IncomingMessage, signal: AbortSignal, limit: number, head: boolean) {
  const charset = /charset=["']?([\w-]+)/i.exec(response.headers["content-type"] ?? "")?.[1];
  let decoder: TextDecoder;
  try { decoder = new TextDecoder(charset ?? "utf-8"); } catch { decoder = new TextDecoder("utf-8"); }
  let html = "";
  let bytes = 0;
  try {
    for await (const chunk of response as AsyncIterable<Buffer>) {
      signal.throwIfAborted();
      const part = chunk.subarray(0, limit - bytes);
      bytes += part.length;
      html += decoder.decode(part, { stream: true });
      // Only the new text and a few characters before it can complete the closing tag.
      if (bytes >= limit || (head && /<\/head\s*>|<body[\s>]/i.test(html.slice(Math.max(0, html.length - part.length - 16))))) break;
    }
  } finally {
    response.destroy();
  }
  return html + decoder.decode();
}
