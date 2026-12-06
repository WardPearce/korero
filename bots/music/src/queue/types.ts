import type { TrackInfo } from "../youtube/types.ts";

export type LoopMode = "off" | "track" | "queue";

export interface Requester {
  accountId: string;
  displayName: string;
}

export interface QueueEntry {
  /** Unique per bot run, for telling identical tracks apart. */
  key: number;
  track: TrackInfo;
  requestedBy: Requester;
  /** Playback restarts after stream failures for this entry. */
  recoveries: number;
}

export type PlayerState = "idle" | "extracting" | "buffering" | "playing" | "paused" | "stopping" | "error";
