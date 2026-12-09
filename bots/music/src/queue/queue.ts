import type { LoopMode, QueueEntry, Requester } from "./types.ts";
import type { TrackInfo } from "../youtube/types.ts";

export type AdvanceReason = "finished" | "skipped" | "failed";

export class QueueFullError extends Error {
  override name = "QueueFullError";
}

/**
 * The current track and the ones waiting after it. Pure state: it never starts playback itself.
 * `maxSize` bounds the waiting tracks; the current one does not count.
 */
export class TrackQueue {
  private entries: QueueEntry[] = [];
  private playing: QueueEntry | null = null;
  private nextKey = 1;
  private mode: LoopMode = "off";
  readonly maxSize: number;

  constructor(maxSize: number) {
    this.maxSize = maxSize;
  }

  get current() { return this.playing; }
  get upcoming(): readonly QueueEntry[] { return this.entries; }
  get loop() { return this.mode; }
  get length() { return this.entries.length; }
  get space() { return Math.max(0, this.maxSize - this.entries.length); }
  get isEmpty() { return !this.playing && this.entries.length === 0; }

  setLoop(mode: LoopMode) {
    this.mode = mode;
  }

  /**
   * Appends tracks in order and returns the new entries with their 1-based queue positions.
   * Throws if none fit; a partial fit adds as many as there is room for.
   */
  add(tracks: TrackInfo[], requestedBy: Requester) {
    if (!tracks.length) return [];
    if (this.space === 0) throw new QueueFullError(`The queue is full (${this.maxSize} tracks).`);
    const added = tracks.slice(0, this.space).map((track): QueueEntry => ({ key: this.nextKey++, track, requestedBy, recoveries: 0 }));
    this.entries.push(...added);
    return added.map((entry) => ({ entry, position: this.entries.indexOf(entry) + 1 }));
  }

  /** Removes the waiting track at a 1-based position. */
  remove(position: number) {
    if (!Number.isInteger(position) || position < 1 || position > this.entries.length) return null;
    return this.entries.splice(position - 1, 1)[0] ?? null;
  }

  /** Removes every waiting track; the current one keeps playing. */
  clear() {
    const count = this.entries.length;
    this.entries = [];
    return count;
  }

  shuffle(random: () => number = Math.random) {
    for (let index = this.entries.length - 1; index > 0; index--) {
      const other = Math.floor(random() * (index + 1));
      [this.entries[index], this.entries[other]] = [this.entries[other]!, this.entries[index]!];
    }
  }

  /**
   * Moves to the next track and returns it, or null when nothing is left.
   * Track loop repeats a finished track; queue loop sends finished and skipped tracks to the back.
   * A failed track is never repeated, so one bad video cannot block the queue.
   */
  advance(reason: AdvanceReason): QueueEntry | null {
    const previous = this.playing;
    if (previous && reason === "finished" && this.mode === "track") {
      previous.recoveries = 0;
      return previous;
    }
    if (previous && reason !== "failed" && this.mode === "queue") {
      previous.recoveries = 0;
      this.entries.push(previous);
    }
    this.playing = this.entries.shift() ?? null;
    return this.playing;
  }

  /** Drops everything, including the current track. */
  reset() {
    this.entries = [];
    this.playing = null;
  }
}
