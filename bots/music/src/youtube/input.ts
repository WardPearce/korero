/** What a `play` argument resolved to. URLs are rebuilt from validated IDs, so yt-dlp never sees user-supplied hosts. */
export type PlayRequest =
  | { kind: "video"; id: string; url: string }
  /** `startId` is the video a `watch?v=…&list=…` link opened the playlist at; playback starts there. */
  | { kind: "playlist"; id: string; url: string; startId?: string }
  | { kind: "search"; query: string; target: string };

export class InputError extends Error {
  override name = "InputError";
}

const videoId = /^[A-Za-z0-9_-]{11}$/;
const playlistId = /^[A-Za-z0-9_-]{2,64}$/;
const youtubeHosts = new Set(["youtube.com", "www.youtube.com", "m.youtube.com", "music.youtube.com", "youtu.be", "www.youtu.be"]);

/**
 * Lists that are not real playlists to queue from a watch link: auto-generated mixes (RD…, effectively endless and
 * personalised), Liked videos, Watch later and the YouTube Music likes list, which are private to their owner.
 */
const personalList = /^(RD|UL|LL$|WL$|LM$)/;

const watchUrl = (id: string) => `https://www.youtube.com/watch?v=${id}`;
const playlistUrl = (id: string) => `https://www.youtube.com/playlist?list=${id}`;

function looksLikeUrl(value: string) {
  return /^[a-z][a-z0-9+.-]*:\/\//i.test(value) || /^(www\.|m\.|music\.)?(youtube\.com|youtu\.be)\//i.test(value);
}

/** Validates a YouTube or YouTube Music link and returns the video or playlist it names. */
export function parseYoutubeUrl(value: string): PlayRequest {
  let url: URL;
  try {
    url = new URL(/^[a-z][a-z0-9+.-]*:\/\//i.test(value) ? value : `https://${value}`);
  } catch {
    throw new InputError("That link is not a valid URL.");
  }
  if (url.protocol !== "https:" && url.protocol !== "http:") throw new InputError("Only http and https links are supported.");
  if (url.username || url.password || (url.port && url.port !== "443" && url.port !== "80")) throw new InputError("That link is not a YouTube link.");
  const host = url.hostname.toLowerCase();
  if (!youtubeHosts.has(host)) throw new InputError("Only YouTube and YouTube Music links are supported.");
  const segments = url.pathname.split("/").filter(Boolean);
  const checkVideo = (id: string | undefined | null) => {
    if (!id || !videoId.test(id)) throw new InputError("That YouTube link does not contain a valid video ID.");
    return { kind: "video", id, url: watchUrl(id) } as const;
  };
  const playlist = (list: string | null | undefined, startId?: string): PlayRequest => {
    if (!list || !playlistId.test(list)) throw new InputError("That YouTube playlist link is not valid.");
    return { kind: "playlist", id: list, url: playlistUrl(list), ...(startId ? { startId } : {}) };
  };
  /** A video opened from a playlist queues the playlist from that video on; mixes and private lists stay one video. */
  const videoIn = (id: string | undefined | null) => {
    const video = checkVideo(id);
    const list = url.searchParams.get("list");
    return list && playlistId.test(list) && !personalList.test(list) ? playlist(list, video.id) : video;
  };
  if (host.endsWith("youtu.be")) return videoIn(segments[0]);
  const [first, second] = segments;
  if (!first) throw new InputError("That YouTube link does not point to a video.");
  if (first === "watch") return videoIn(url.searchParams.get("v"));
  if (first === "playlist") return playlist(url.searchParams.get("list"));
  // YouTube Music shows playlists at /browse/VL<playlist ID>.
  if (first === "browse" && second?.startsWith("VL")) return playlist(second.slice(2));
  if (["shorts", "live", "embed", "v"].includes(first)) return checkVideo(second);
  throw new InputError("That YouTube link does not point to a video or playlist.");
}

/** Normalises free text for a YouTube search: no control characters, single spaces, bounded length. */
export function sanitizeQuery(value: string, maxLength: number) {
  // eslint-disable-next-line no-control-regex
  const cleaned = value.normalize("NFKC").replace(/[\u0000-\u001f\u007f-\u009f\u200b-\u200f\u2028-\u202e\u2066-\u2069]/g, " ")
    .replace(/\s+/g, " ").trim();
  if (!cleaned) throw new InputError("Tell me what to play: a YouTube link or some search words.");
  if ([...cleaned].length > maxLength) throw new InputError(`Search terms can be at most ${maxLength} characters.`);
  return cleaned;
}

/** Turns the argument of `play` into a validated request. */
export function parsePlayInput(raw: string, maxQueryLength: number): PlayRequest {
  const value = raw.trim().replace(/^<(.+)>$/, "$1");
  if (looksLikeUrl(value) && !/\s/.test(value)) return parseYoutubeUrl(value);
  const query = sanitizeQuery(value, maxQueryLength);
  return { kind: "search", query, target: `ytsearch1:${query}` };
}
