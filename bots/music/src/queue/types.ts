import type { Inline } from "../utils/rich.ts";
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
  /**
   * Where this entry's first "Now playing" (or failure) notice goes instead of a new message: the play command's
   * own message, so looking up, finding and starting a track read as one message. Used once, then cleared.
   */
  status?: StatusUpdate;
}

/** Shows one line of news about a track, replacing the previous one. */
export type StatusUpdate = (line: Inline[]) => void;

export type PlayerState = "idle" | "extracting" | "buffering" | "playing" | "paused" | "stopping" | "error";
