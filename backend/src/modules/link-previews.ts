import { lookup as dnsLookup, type LookupAddress } from "node:dns";
import { request as httpRequest, type IncomingMessage } from "node:http";
import { request as httpsRequest } from "node:https";
import { BlockList, isIP } from "node:net";
import { fail } from "../security/errors";

/** A photo, video or looping GIF attached to a post. Every URL is `https`. */
export type LinkPreviewMedia = {
  type: "image" | "video" | "gif";
  url: string;
  thumbnail: string | null;
  width: number | null;
  height: number | null;
};

/** An X post, read from the configured FxTwitter-compatible API. */
export type LinkPreviewPost = {
  url: string;
  authorName: string;
  authorHandle: string;
  authorAvatar: string | null;
  /** Plain text with line breaks kept. */
  text: string;
  publishedAt: string | null;
  replies: number | null;
  reposts: number | null;
  likes: number | null;
  media: LinkPreviewMedia[];
  /** The post this one quotes; quotes are not nested further. */
  quote: LinkPreviewPost | null;
};

/**
 * What a client needs to draw a link card. `kind` is `image` or `video` when the URL serves that media directly,
 * and `post` when `post` describes an X post. Posts also fill `title`, `description` and `image`, so a client that
 * only knows page cards can still show one.
 */
export type LinkPreview = {
  url: string;
  kind: "page" | "image" | "video" | "post";
  title: string | null;
  description: string | null;
  siteName: string | null;
  image: string | null;
  themeColor: string | null;
  /** The page asks for its image to be shown wide, as `twitter:card = summary_large_image` does. */
  largeImage: boolean;
  author: string | null;
  /** ISO 8601. */
  publishedAt: string | null;
  /** The site's `https` icon. */
  icon: string | null;
  /** An `https` MP4 or WebM file the page names as its video. */
  video: string | null;
  post: LinkPreviewPost | null;
};

export const maxPreviewUrlLength = 2048;
/** Where X post links are read from when `messaging.x_post_previews` is on. */
export const fxTwitterApi = "https://api.fxtwitter.com";
const maxRedirects = 3;
const timeoutMs = 5000;
const maxHtmlBytes = 512 * 1024;
const maxJsonBytes = 256 * 1024;
const maxPostMedia = 4;
const cacheEntries = 1024;
const cacheMs = 60 * 60_000;
const failureCacheMs = 10 * 60_000;
const maxConcurrent = 8;
const userAgent = "Mozilla/5.0 (compatible; KoreroLinkPreview/1.0; +https://korero.chat)";

const blocked = new BlockList();
for (const [network, prefix] of [
  ["0.0.0.0", 8], ["10.0.0.0", 8], ["100.64.0.0", 10], ["127.0.0.0", 8], ["169.254.0.0", 16], ["172.16.0.0", 12],
  ["192.0.0.0", 24], ["192.0.2.0", 24], ["192.88.99.0", 24], ["192.168.0.0", 16], ["198.18.0.0", 15],
  ["198.51.100.0", 24], ["203.0.113.0", 24], ["224.0.0.0", 4], ["240.0.0.0", 4],
] as const) blocked.addSubnet(network, prefix, "ipv4");
// Global unicast IPv6 is 2000::/3. Within it, block documentation, Teredo, 6to4 and NAT64,
// whose embedded IPv4 addresses could point back at private networks.
const globalIpv6 = new BlockList();
globalIpv6.addSubnet("2000::", 3, "ipv6");
for (const [network, prefix] of [["2001::", 32], ["2001:db8::", 32], ["2002::", 16], ["64:ff9b::", 96]] as const) {
  blocked.addSubnet(network, prefix, "ipv6");
}

/** Whether an address is publicly routable, so the server may fetch from it on a client's behalf. */
export function isPublicAddress(address: string) {
  const mapped = address.toLowerCase().match(/^::ffff:(\d+\.\d+\.\d+\.\d+)$/);
  const ip = mapped ? mapped[1]! : address;
  const family = isIP(ip);
  if (family === 4) return !blocked.check(ip, "ipv4");
  if (family === 6) return globalIpv6.check(ip, "ipv6") && !blocked.check(ip, "ipv6");
  return false;
}

/** Accepts http and https URLs without credentials on their default ports, or on one of `ports`. */
export function previewableUrl(value: string, ports: readonly string[] = []) {
  if (value.length > maxPreviewUrlLength) return undefined;
  const url = URL.parse(value);
  if (!url || (url.protocol !== "https:" && url.protocol !== "http:") || url.username || url.password) return undefined;
  if (url.port && !ports.includes(url.port)) return undefined;
  url.hash = "";
  return url;
}

const truncate = (text: string, length: number) => text.length > length ? `${text.slice(0, length - 1).trimEnd()}…` : text;

const clean = (value: string | undefined, length: number) => {
  const text = value?.replace(/\s+/g, " ").trim();
  return text ? truncate(text, length) : null;
};

/** Like `clean`, but keeps single and double line breaks. */
const cleanLines = (value: string | undefined, length: number) => {
  const text = value?.replace(/\r\n?/g, "\n").replace(/[^\S\n]+/g, " ").replace(/ ?\n ?/g, "\n").replace(/\n{3,}/g, "\n\n").trim();
  return text ? truncate(text, length) : "";
};

/** An absolute `https` URL short enough to return, resolved against `base` when given. */
const secureUrl = (value: unknown, base?: URL) => {
  const url = typeof value === "string" ? URL.parse(value.trim(), base) : null;
  // Clients load these themselves, so they must not be mixed content.
  return url?.protocol === "https:" && url.href.length <= maxPreviewUrlLength ? url.href : null;
};

/** An ISO 8601 time from a date string or epoch milliseconds, or null when it is not a usable date. */
const isoTime = (value: string | number | undefined) => {
  if (value === undefined || value === "") return null;
  const time = typeof value === "number" ? value : Date.parse(value.trim());
  // Years 1970 to 9999, so the result is always a valid ISO string.
  return Number.isFinite(time) && time > 0 && time < 253402300800000 ? new Date(time).toISOString() : null;
};

const empty = { title: null, description: null, siteName: null, image: null, themeColor: null, largeImage: false,
  author: null, publishedAt: null, icon: null, video: null, post: null } satisfies Omit<LinkPreview, "url" | "kind">;

const xHosts = new Set(["x.com", "www.x.com", "mobile.x.com", "twitter.com", "www.twitter.com", "mobile.twitter.com",
  "fxtwitter.com", "www.fxtwitter.com", "vxtwitter.com", "fixupx.com", "fixvx.com"]);

/** The post ID of an X or Twitter status URL, including common embed-fixing mirrors of those hosts. */
export function xPostId(url: URL) {
  if (!xHosts.has(url.hostname.toLowerCase())) return undefined;
  return /^\/(?:\w{1,15}|i\/web)\/status(?:es)?\/(\d{1,20})(?:\/|$)/.exec(url.pathname)?.[1];
}

const record = (value: unknown) =>
  value && typeof value === "object" && !Array.isArray(value) ? value as Record<string, unknown> : undefined;
const string = (value: unknown) => typeof value === "string" ? value : undefined;
const count = (value: unknown) => typeof value === "number" && Number.isSafeInteger(value) && value >= 0 ? value : null;
const dimension = (value: unknown) => typeof value === "number" && Number.isInteger(value) && value > 0 && value <= 100_000 ? value : null;

/** Reads a post from an FxTwitter `tweet` object. Links go only to X, whatever the API returns. */
export function parsePost(value: unknown, quoted = false): LinkPreviewPost | null {
  const post = record(value);
  const author = record(post?.author);
  const handle = string(author?.screen_name);
  const url = secureUrl(post?.url);
  const host = url ? new URL(url).hostname : "";
  if (!post || !author || !handle || !/^\w{1,15}$/.test(handle) || !url || (host !== "x.com" && host !== "twitter.com")) return null;
  const all = record(post.media)?.all;
  const media = (Array.isArray(all) ? all : []).flatMap((item): LinkPreviewMedia[] => {
    const entry = record(item);
    const type = entry?.type === "photo" ? "image" : entry?.type === "video" || entry?.type === "gif" ? entry.type : undefined;
    const source = secureUrl(entry?.url);
    if (!entry || !type || !source) return [];
    return [{ type, url: source, thumbnail: secureUrl(entry.thumbnail_url), width: dimension(entry.width), height: dimension(entry.height) }];
  }).slice(0, maxPostMedia);
  const timestamp = post.created_timestamp;
  return {
    url,
    authorName: clean(string(author.name), 100) ?? handle,
    authorHandle: handle,
    authorAvatar: secureUrl(author.avatar_url),
    text: cleanLines(string(post.text), 1000),
    publishedAt: typeof timestamp === "number" ? isoTime(timestamp * 1000) : null,
    replies: count(post.replies),
    reposts: count(post.retweets),
    likes: count(post.likes),
    media,
    quote: quoted ? null : parsePost(post.quote, true),
  };
}

function postPreview(post: LinkPreviewPost): LinkPreview {
  return {
    ...empty,
    url: post.url,
    kind: "post",
    title: `${post.authorName} (@${post.authorHandle})`,
    description: post.text ? clean(post.text, 400) : null,
    siteName: "X",
    image: post.media.find((item) => item.type === "image")?.url ?? post.media[0]?.thumbnail ?? null,
    largeImage: post.media.length > 0,
    author: `@${post.authorHandle}`,
    publishedAt: post.publishedAt,
    icon: post.authorAvatar,
    post,
  };
}

/** Reads OpenGraph, Twitter and standard metadata from the head of an HTML document. */
export async function parsePreview(html: string, pageUrl: URL): Promise<LinkPreview> {
  const meta = new Map<string, string>();
  const icons = new Map<string, string>();
  let title = "";
  let inTitle = false;
  await new HTMLRewriter()
    .on("link[rel][href]", {
      element(element) {
        const rel = element.getAttribute("rel")!.toLowerCase().split(/\s+/);
        const kind = rel.includes("icon") ? "icon" : rel.includes("apple-touch-icon") ? "apple-touch-icon" : undefined;
        if (kind && !icons.has(kind)) icons.set(kind, element.getAttribute("href")!);
      },
    })
    .on("meta", {
      element(element) {
        const key = (element.getAttribute("property") ?? element.getAttribute("name"))?.trim().toLowerCase();
        const content = element.getAttribute("content");
        if (key && content !== null && !meta.has(key)) meta.set(key, content);
      },
    })
    .on("title", {
      element(element) {
        if (title) return;
        inTitle = true;
        element.onEndTag(() => { inTitle = false; });
      },
      text(chunk) { if (inTitle) title += chunk.text; },
    })
    .transform(new Response(html))
    .text();
  const decode = (value: string | undefined) => value?.replace(/&(?:#(\d+)|#x([\da-f]+)|(amp|lt|gt|quot|apos|nbsp));/gi,
    (_, decimal: string, hex: string, name: string) => {
      if (name) return { amp: "&", lt: "<", gt: ">", quot: "\"", apos: "'", nbsp: " " }[name.toLowerCase()]!;
      const code = decimal ? Number(decimal) : parseInt(hex, 16);
      return code > 0 && code <= 0x10ffff ? String.fromCodePoint(code) : "";
    });
  const read = (...keys: string[]) => decode(keys.map((key) => meta.get(key)).find((value) => value?.trim()));
  const image = secureUrl(read("og:image:secure_url", "og:image", "og:image:url", "twitter:image", "twitter:image:src"), pageUrl);
  const themeColor = read("theme-color")?.trim();
  // A summary card asks for a thumbnail. Otherwise a wide, large image is shown wide, as most OpenGraph images are.
  const card = read("twitter:card")?.trim().toLowerCase();
  const width = Number(read("og:image:width")), height = Number(read("og:image:height"));
  const largeImage = Boolean(image) && (card === "summary_large_image"
    || (card !== "summary" && width >= 400 && height > 0 && width >= height * 1.2));
  // `article:author` is often a profile URL rather than a name.
  const author = clean(read("author", "article:author", "twitter:creator"), 100);
  const videoType = read("og:video:type")?.trim().toLowerCase();
  const video = secureUrl(read("og:video:secure_url", "og:video:url", "og:video"), pageUrl);
  const playable = video && (videoType ? /^video\/(?:mp4|webm)$/.test(videoType) : /\.(?:mp4|webm)$/i.test(new URL(video).pathname));
  const iconValue = icons.get("icon") ?? icons.get("apple-touch-icon");
  return {
    url: pageUrl.href,
    kind: "page",
    title: clean(read("og:title", "twitter:title") ?? decode(title), 200),
    description: clean(read("og:description", "twitter:description", "description"), 400),
    siteName: clean(read("og:site_name", "application-name"), 100),
    image,
    themeColor: themeColor && /^#(?:[\da-f]{3}|[\da-f]{6})$/i.test(themeColor) ? themeColor.toLowerCase() : null,
    largeImage,
    author: author && !/^https?:\/\//i.test(author) ? author : null,
    publishedAt: isoTime(read("article:published_time", "og:published_time", "published_time", "date")),
    icon: iconValue ? secureUrl(decode(iconValue), pageUrl) : null,
    video: playable ? video : null,
    post: null,
  };
}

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
