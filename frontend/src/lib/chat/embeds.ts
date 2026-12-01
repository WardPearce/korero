import { chatLinkUrl, sanitizeChatMarkup } from "./rich-chat";

export type MediaKind = "image" | "video";

/** Links shown as embeds below one message. More are left as plain links. */
export const maxEmbedsPerMessage = 3;

// SVG is left out: an attachment is a file someone uploaded, and an SVG can carry script.
const imageTypes: Record<string, string> = {
  png: "image/png", jpg: "image/jpeg", jpeg: "image/jpeg", gif: "image/gif", webp: "image/webp", avif: "image/avif",
};
const videoTypes: Record<string, string> = { mp4: "video/mp4", m4v: "video/mp4", webm: "video/webm", mov: "video/quicktime", ogv: "video/ogg" };

function extension(name: string) {
  const match = /\.([a-z\d]{2,5})$/i.exec(name);
  return match ? match[1]!.toLowerCase() : "";
}

/** The MIME type for a file name the client can preview, or undefined. */
export function mediaType(name: string) {
  const ext = extension(name);
  return imageTypes[ext] ?? videoTypes[ext];
}

// Audio plays in its own player, never the video player, so `.webm` stays video and recorded memos use `.weba`.
const audioTypes: Record<string, string> = {
  weba: "audio/webm", ogg: "audio/ogg", oga: "audio/ogg", opus: "audio/ogg", m4a: "audio/mp4", mp3: "audio/mpeg",
  wav: "audio/wav", flac: "audio/flac",
};

/** The MIME type for an audio file name the client can play, or undefined. */
export function audioType(name: string): string | undefined {
  return audioTypes[extension(name)];
}

export function mediaKind(name: string): MediaKind | undefined {
  const type = mediaType(name);
  return type ? type.startsWith("image/") ? "image" : "video" : undefined;
}

/** A URL whose path names an image or video file. */
export function directMediaKind(url: string): MediaKind | undefined {
  const parsed = URL.parse(url);
  return parsed && parsed.protocol === "https:" ? mediaKind(parsed.pathname) : undefined;
}

const youtubeHosts = new Set(["youtube.com", "www.youtube.com", "m.youtube.com", "music.youtube.com", "youtube-nocookie.com", "www.youtube-nocookie.com"]);
const youtubeIdPattern = /^[\w-]{11}$/;

/** The video ID and start time of a YouTube watch, share, Shorts, live or embed URL. */
export function youtubeVideo(url: string): { id: string; start: number } | undefined {
  const parsed = URL.parse(url);
  if (!parsed || (parsed.protocol !== "https:" && parsed.protocol !== "http:")) return undefined;
  const host = parsed.hostname.toLowerCase();
  let id: string | undefined;
  if (host === "youtu.be") id = parsed.pathname.split("/")[1];
  else if (youtubeHosts.has(host)) {
    const [section, value] = parsed.pathname.split("/").slice(1);
    if (section === "watch") id = parsed.searchParams.get("v") ?? undefined;
    else if (section === "shorts" || section === "live" || section === "embed" || section === "v") id = value;
  }
  if (!id || !youtubeIdPattern.test(id)) return undefined;
  const time = parsed.searchParams.get("t") ?? parsed.searchParams.get("start") ?? "";
  const parts = /^(?:(\d+)h)?(?:(\d+)m)?(?:(\d+)s?)?$/.exec(time);
  const start = parts ? Number(parts[1] ?? 0) * 3600 + Number(parts[2] ?? 0) * 60 + Number(parts[3] ?? 0) : 0;
  return { id, start: Number.isFinite(start) ? start : 0 };
}

const textLink = /\b(?:https?:\/\/|www\.)[^\s<>"']+/gi;

/** Trims trailing punctuation and unbalanced closing brackets, as the message renderer does. */
export function trimLink(text: string) {
  let label = text.replace(/[.,!?;:]+$/, "");
  for (const [open, close] of [["(", ")"], ["[", "]"], ["{", "}"]]) {
    if (label.endsWith(close!) && !label.includes(open!)) label = label.slice(0, -1);
  }
  return label;
}

function textLinks(text: string) {
  return [...text.matchAll(textLink)].flatMap(([match]) => {
    const label = trimLink(match);
    const url = chatLinkUrl(/^www\./i.test(label) ? `https://${label}` : label);
    return url ? [url] : [];
  });
}

/** The distinct web links in a message, in order, skipping links inside code. */
export function messageLinks(text: string, html?: string) {
  const found: string[] = [];
  const markup = html ? sanitizeChatMarkup(html) : undefined;
  if (markup) {
    for (const code of markup.querySelectorAll("code, pre")) code.remove();
    const walker = document.createTreeWalker(markup, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT);
    while (walker.nextNode()) {
      const node = walker.currentNode;
      if (node instanceof HTMLAnchorElement) {
        if (node.getAttribute("href")) found.push(node.href);
      } else if (node.nodeType === Node.TEXT_NODE && !node.parentElement?.closest("a")) {
        found.push(...textLinks(node.textContent ?? ""));
      }
    }
  } else {
    found.push(...textLinks(text.replace(/`[^`]*`/g, " ")));
  }
  return [...new Set(found)].slice(0, maxEmbedsPerMessage);
}
