import type { AudioFormat, TrackInfo } from "./types.ts";

/** The parts of yt-dlp's info JSON we read. Every field is optional because extractors omit what they do not know. */
export interface YtDlpInfo {
  _type?: string;
  id?: string;
  title?: string;
  fulltitle?: string;
  track?: string;
  artist?: string;
  artists?: string[];
  creator?: string;
  creators?: string[];
  uploader?: string;
  channel?: string;
  duration?: number;
  thumbnail?: string;
  thumbnails?: { url?: string; preference?: number }[];
  webpage_url?: string;
  url?: string;
  is_live?: boolean;
  live_status?: string;
  format_id?: string;
  acodec?: string;
  vcodec?: string;
  abr?: number;
  tbr?: number;
  protocol?: string;
  http_headers?: Record<string, string>;
  requested_formats?: YtDlpInfo[];
  entries?: (YtDlpInfo | null)[];
  ie_key?: string;
}

export class MetadataError extends Error {
  override name = "MetadataError";
}

const videoId = /^[A-Za-z0-9_-]{11}$/;

/** A display string from yt-dlp: no control characters, trimmed, bounded; null when empty. */
export const clean = (value: unknown, max = 200) =>
  // eslint-disable-next-line no-control-regex
  typeof value === "string" && value.trim() ? value.replace(/[\u0000-\u001f\u007f]/g, " ").trim().slice(0, max) : null;

/** "Artist - Topic" channels are auto-generated for an artist; the suffix is noise in a now-playing line. */
const channelName = (value: unknown) => clean(value)?.replace(/\s+-\s+Topic$/, "") ?? null;

function artistOf(info: YtDlpInfo) {
  const credited = info.artists?.filter((name) => typeof name === "string" && name.trim()) ?? [];
  if (credited.length) return clean(credited.join(", "));
  return clean(info.artist) ?? clean(info.creators?.join(", ")) ?? clean(info.creator);
}

export function trackInfo(info: YtDlpInfo): TrackInfo {
  const id = info.id;
  if (!id || !videoId.test(id)) throw new MetadataError("yt-dlp did not return a YouTube video ID.");
  const duration = typeof info.duration === "number" && Number.isFinite(info.duration) && info.duration > 0 ? Math.round(info.duration) : null;
  const thumbnail = clean(info.thumbnail, 2048) ?? clean(info.thumbnails?.at(-1)?.url, 2048);
  return {
    id,
    title: clean(info.track) ?? clean(info.title) ?? clean(info.fulltitle) ?? `YouTube video ${id}`,
    artist: artistOf(info),
    uploader: channelName(info.channel) ?? channelName(info.uploader),
    durationSeconds: duration,
    thumbnail: thumbnail?.startsWith("https://") ? thumbnail : null,
    url: `https://www.youtube.com/watch?v=${id}`,
    isLive: info.is_live === true || info.live_status === "is_live" || info.live_status === "is_upcoming",
  };
}

/** Describes the audio format yt-dlp picked, from a full (not flat) extraction. */
export function audioFormat(info: YtDlpInfo): AudioFormat | undefined {
  const formats = info.requested_formats?.length ? info.requested_formats : [info];
  const audio = formats.find((format) => format.acodec && format.acodec !== "none") ?? formats[0];
  if (!audio?.format_id) return undefined;
  const bitrate = audio.abr ?? audio.tbr;
  return {
    formatId: clean(audio.format_id, 64) ?? "unknown",
    codec: clean(audio.acodec, 64),
    bitrateKbps: typeof bitrate === "number" && Number.isFinite(bitrate) ? Math.round(bitrate) : null,
    protocol: clean(audio.protocol, 32) ?? "https",
  };
}

/** A fully extracted video: metadata plus the format yt-dlp chose. Fails when no audio format was offered. */
export function extractedTrack(info: YtDlpInfo): TrackInfo {
  const format = audioFormat(info);
  if (!format) throw new MetadataError("yt-dlp did not find a playable audio format.");
  return { ...trackInfo(info), format };
}
