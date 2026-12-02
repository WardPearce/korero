import { maxPreviewUrlLength } from "./addresses";
import type { LinkPreview, LinkPreviewMedia, LinkPreviewPost } from "./types";

/** Media items kept per post. */
const maxPostMedia = 4;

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

export const empty = { title: null, description: null, siteName: null, image: null, themeColor: null, largeImage: false,
  author: null, publishedAt: null, icon: null, video: null, post: null } satisfies Omit<LinkPreview, "url" | "kind">;

const xHosts = new Set(["x.com", "www.x.com", "mobile.x.com", "twitter.com", "www.twitter.com", "mobile.twitter.com",
  "fxtwitter.com", "www.fxtwitter.com", "vxtwitter.com", "fixupx.com", "fixvx.com"]);

/** The post ID of an X or Twitter status URL, including common embed-fixing mirrors of those hosts. */
export function xPostId(url: URL) {
  if (!xHosts.has(url.hostname.toLowerCase())) return undefined;
  return /^\/(?:\w{1,15}|i\/web)\/status(?:es)?\/(\d{1,20})(?:\/|$)/.exec(url.pathname)?.[1];
}

export const record = (value: unknown) =>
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

export function postPreview(post: LinkPreviewPost): LinkPreview {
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
