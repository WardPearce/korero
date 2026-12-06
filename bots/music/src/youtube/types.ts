/** The audio format yt-dlp selected when the track was checked. Informational: playback selects again. */
export interface AudioFormat {
  formatId: string;
  codec: string | null;
  bitrateKbps: number | null;
  /** yt-dlp's protocol name, such as `https` or `m3u8_native`. */
  protocol: string;
}

/**
 * A track as yt-dlp described it. Stream URLs are deliberately not kept: YouTube binds them to the session that
 * extracted them, so a stored URL fails with 403 when fetched later or by another process. Playback runs yt-dlp
 * again, which extracts and downloads in one session.
 */
export interface TrackInfo {
  /** The YouTube video ID. */
  id: string;
  title: string;
  /** Credited artist from YouTube Music metadata. Null when YouTube does not say; the uploader is not assumed to be the artist. */
  artist: string | null;
  /** Channel or uploader name. */
  uploader: string | null;
  durationSeconds: number | null;
  thumbnail: string | null;
  /** Canonical watch URL. */
  url: string;
  isLive: boolean;
  /** Present when the track was fully extracted rather than listed from a playlist. */
  format?: AudioFormat;
}
