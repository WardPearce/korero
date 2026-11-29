import { lookup as dnsLookup, type LookupAddress } from "node:dns";
import { request as httpRequest, type IncomingMessage } from "node:http";
import { request as httpsRequest } from "node:https";
import { BlockList, isIP } from "node:net";
import { fail } from "../security/errors";

/** What a client needs to draw a link card. `kind` is `image` or `video` when the URL serves that media directly. */
export type LinkPreview = {
  url: string;
  kind: "page" | "image" | "video";
  title: string | null;
  description: string | null;
  siteName: string | null;
  image: string | null;
  themeColor: string | null;
};

export const maxPreviewUrlLength = 2048;
const maxRedirects = 3;
const timeoutMs = 5000;
const maxHtmlBytes = 512 * 1024;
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

const clean = (value: string | undefined, length: number) => {
  const text = value?.replace(/\s+/g, " ").trim();
  if (!text) return null;
  return text.length > length ? `${text.slice(0, length - 1).trimEnd()}…` : text;
};

/** Reads OpenGraph, Twitter and standard metadata from the head of an HTML document. */
export async function parsePreview(html: string, pageUrl: URL): Promise<LinkPreview> {
  const meta = new Map<string, string>();
  let title = "";
  let inTitle = false;
  await new HTMLRewriter()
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
  const imageValue = read("og:image:secure_url", "og:image", "og:image:url", "twitter:image", "twitter:image:src");
  const image = imageValue ? URL.parse(imageValue.trim(), pageUrl) : null;
  const themeColor = read("theme-color")?.trim();
  return {
    url: pageUrl.href,
    kind: "page",
    title: clean(read("og:title", "twitter:title") ?? decode(title), 200),
    description: clean(read("og:description", "twitter:description", "description"), 400),
    siteName: clean(read("og:site_name", "application-name"), 100),
    // Clients load the image themselves, so it must not be mixed content.
    image: image?.protocol === "https:" && image.href.length <= maxPreviewUrlLength ? image.href : null,
    themeColor: themeColor && /^#(?:[\da-f]{3}|[\da-f]{6})$/i.test(themeColor) ? themeColor.toLowerCase() : null,
  };
}

type Lookup = (hostname: string, options: { all: true }, callback: (error: NodeJS.ErrnoException | null, addresses: LookupAddress[]) => void) => void;

export class LinkPreviews {
  private readonly cache = new Map<string, { expires: number; preview: Promise<LinkPreview | null> }>();
  private active = 0;
  private readonly allowAddress: (address: string) => boolean;
  private readonly lookup: Lookup;
  private readonly ports: readonly string[];

  /** `allowAddress`, `lookup` and `ports` exist for tests, which serve pages from loopback on a random port. */
  constructor(readonly enabled: boolean, options: { allowAddress?: (address: string) => boolean; lookup?: Lookup; ports?: string[] } = {}) {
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
        return { url: url.href, kind: type.startsWith("image/") ? "image" : "video", title: null, description: null, siteName: null, image: null, themeColor: null } satisfies LinkPreview;
      }
      if (type !== "text/html" && type !== "application/xhtml+xml") {
        response.destroy();
        return null;
      }
      const html = await readHead(response, deadline);
      const preview = await parsePreview(html, url);
      return preview.title || preview.description || preview.image ? preview : null;
    }
  }

  private get(url: URL, signal: AbortSignal) {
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
        headers: { "user-agent": userAgent, accept: "text/html,application/xhtml+xml;q=0.9,*/*;q=0.1", "accept-language": "en" },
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

/** Reads the document until its head ends or the size limit is reached. */
async function readHead(response: IncomingMessage, signal: AbortSignal) {
  const charset = /charset=["']?([\w-]+)/i.exec(response.headers["content-type"] ?? "")?.[1];
  let decoder: TextDecoder;
  try { decoder = new TextDecoder(charset ?? "utf-8"); } catch { decoder = new TextDecoder("utf-8"); }
  let html = "";
  let bytes = 0;
  try {
    for await (const chunk of response as AsyncIterable<Buffer>) {
      signal.throwIfAborted();
      const part = chunk.subarray(0, maxHtmlBytes - bytes);
      bytes += part.length;
      html += decoder.decode(part, { stream: true });
      // Only the new text and a few characters before it can complete the closing tag.
      if (bytes >= maxHtmlBytes || /<\/head\s*>|<body[\s>]/i.test(html.slice(Math.max(0, html.length - part.length - 16)))) break;
    }
  } finally {
    response.destroy();
  }
  return html + decoder.decode();
}
