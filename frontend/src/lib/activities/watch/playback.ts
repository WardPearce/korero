import { expectedPlayback, type WatchPlayback } from "korero-chat/source";

export interface PlaybackSample {
  position: number;
  duration: number;
  paused: boolean;
  buffering: boolean;
  ended: boolean;
  rate: number;
  rates: readonly number[];
}

export interface PlaybackAdapter {
  sample(): PlaybackSample | undefined;
  play(): void;
  pause(): void;
  seek(position: number): void;
  rate(rate: number): void;
  volume(volume: number, muted: boolean): void;
  smoothRates: boolean;
  dispose(): void;
}

export interface SyncThresholds {
  close: number;
  seek: number;
  seekInterval: number;
}

const defaultThresholds: SyncThresholds = { close: 0.25, seek: 1, seekInterval: 2500 };

export class PlaybackSync {
  private lastSeek = -Infinity;
  private lastCommand = -Infinity;

  constructor(private readonly thresholds = defaultThresholds) {}

  reconcile(adapter: PlaybackAdapter, playback: WatchPlayback, serverTime: number, monotonic: number,
    { seekNow = false, resume = false, blocked = false } = {}) {
    const sample = adapter.sample();
    if (!sample) return "loading";
    const playing = playback.status === "playing";
    const target = Math.min(sample.duration || Infinity, expectedPlayback(playback, serverTime));
    const drift = target - sample.position;
    const nominalRate = adapter.smoothRates || sample.rates.includes(playback.rate) ? playback.rate : 1;
    let rate = nominalRate;
    const { close, seek, seekInterval } = this.thresholds;

    if (!playing && !sample.paused) adapter.pause();
    if (!seekNow && sample.buffering && playing) return "buffering";
    if ((seekNow && Math.abs(drift) > 0.05) || (Math.abs(drift) > (playing ? seek : close) && monotonic - this.lastSeek >= seekInterval)) {
      this.lastSeek = monotonic;
      adapter.seek(target);
    } else if (playing && adapter.smoothRates && Math.abs(drift) >= close && Math.abs(drift) <= seek) {
      rate = Math.max(0.25, Math.min(2, nominalRate * (drift > 0 ? 1.08 : 0.92)));
    }
    if (Math.abs(sample.rate - rate) > 0.01) adapter.rate(rate);
    if (playing && blocked && !resume) return "blocked";
    if (playing && sample.paused && target < (sample.duration || Infinity) && (resume || monotonic - this.lastCommand >= 1500)) {
      this.lastCommand = monotonic;
      adapter.play();
    }
    return Math.abs(drift) < close ? "synced" : "syncing";
  }
}

/** Prefer a low-latency clock sample and replace it periodically when the route changes. */
export class PlaybackClock {
  offset = 0;
  private bestRoundTrip = Infinity;
  private lastSample = -Infinity;

  observe(offset: number, roundTrip: number, now: number) {
    if (!Number.isFinite(offset) || (roundTrip > this.bestRoundTrip && now - this.lastSample < 90_000)) return;
    this.offset = offset;
    this.bestRoundTrip = roundTrip;
    this.lastSample = now;
  }
}


export function formatPlaybackTime(seconds: number) {
  const elapsed = Number.isFinite(seconds) ? Math.max(0, Math.floor(seconds)) : 0;
  const hours = Math.floor(elapsed / 3600);
  const minutes = Math.floor(elapsed / 60) % 60;
  const remainder = String(elapsed % 60).padStart(2, "0");
  return hours ? `${hours}:${String(minutes).padStart(2, "0")}:${remainder}` : `${minutes}:${remainder}`;
}
