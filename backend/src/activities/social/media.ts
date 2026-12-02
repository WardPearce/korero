import { isIP } from "node:net";
import type { MediaSource } from "../../../../sdk/src/watch-party";
import { fail } from "../../security/errors";

interface MediaProvider {
  matches(url: URL): boolean;
  source(url: URL): MediaSource;
}

const youtubeHosts = new Set(["youtube.com", "www.youtube.com", "m.youtube.com", "music.youtube.com",
  "youtu.be", "youtube-nocookie.com", "www.youtube-nocookie.com"]);

const providers: MediaProvider[] = [
  {
    matches: (url) => youtubeHosts.has(url.hostname),
    source(url) {
      if (url.port) fail("INVALID_REQUEST");
      const videoId = url.hostname === "youtu.be" ? /^\/([\w-]+)\/?$/.exec(url.pathname)?.[1]
        : url.pathname === "/watch" ? url.searchParams.get("v")
          : /^\/(?:shorts|embed)\/([\w-]+)\/?$/.exec(url.pathname)?.[1];
      if (!videoId || !/^[A-Za-z0-9_-]{11}$/.test(videoId)) fail("INVALID_REQUEST");
      return { provider: "youtube", videoId };
    },
  },
  {
    matches: () => true,
    source(url) {
      // Shared direct sources are public URLs; keep credentials and signed query parameters out of session state.
      const host = url.hostname.replace(/\.$/, "");
      if (url.search || !host.includes(".") || isIP(host) || /\.(?:localhost|local|internal|test|invalid|example|onion|lan|home\.arpa)$/.test(host)) {
        fail("INVALID_REQUEST");
      }
      url.hash = "";
      return { provider: "video", url: url.href };
    },
  },
];

export function mediaSource(input: unknown, maxBytes: number): MediaSource {
  if (typeof input !== "string" || Buffer.byteLength(input) > maxBytes || !/^https:\/\//i.test(input) ||
      /[\u0000-\u0020\u007f\\]/.test(input)) fail("INVALID_REQUEST");
  let url: URL;
  try { url = new URL(input); } catch { return fail("INVALID_REQUEST"); }
  if (url.protocol !== "https:" || url.username || url.password || Buffer.byteLength(url.href) > maxBytes) fail("INVALID_REQUEST");
  return providers.find((provider) => provider.matches(url))!.source(url);
}
