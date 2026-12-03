export type MediaSource = { provider: "youtube"; videoId: string } | { provider: "video"; url: string };
export type WatchControl = "organiser" | "everyone";

export interface WatchItem {
  id: number;
  source: MediaSource;
  addedBy: string;
  addedByName: string;
}

export interface WatchPlayback {
  status: "paused" | "playing" | "ended";
  position: number;
  timestamp: number;
  rate: number;
}

export interface WatchView extends WatchPlayback {
  current: number | null;
  generation: number;
  seekRevision: number;
  queueRevision: number;
  queue: WatchItem[];
  controls: WatchControl;
  additions: WatchControl;
  skipSponsors?: boolean;
  controllerId: string;
  maxUrlBytes: number;
}

export function expectedPlayback(playback: WatchPlayback, serverNow: number) {
  return playback.position + (playback.status === "playing" ? Math.max(0, serverNow - playback.timestamp) / 1000 * playback.rate : 0);
}
