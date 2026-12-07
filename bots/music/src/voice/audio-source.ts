import { EventEmitter } from "node:events";
import { applyGain, bytesForMs, channelCount, frameMs, frameSamples, PcmBuffer, sampleRate, volumeGain } from "./pcm.ts";
import type { AudioData } from "./wrtc.ts";

export interface FrameSink {
  onData(data: AudioData): void;
}

export interface Clock {
  now(): number;
  setTimeout(callback: () => void, ms: number): unknown;
  clearTimeout(handle: unknown): void;
}

export const systemClock: Clock = {
  now: () => performance.now(),
  setTimeout: (callback, ms) => setTimeout(callback, ms),
  clearTimeout: (handle) => clearTimeout(handle as ReturnType<typeof setTimeout>),
};

export interface FramePumpOptions {
  /** Bytes buffered before `write` asks the producer to wait. */
  bufferMs?: number;
  volume?: number;
  clock?: Clock;
  /** How often the pump wakes; each wake sends every frame that has fallen due. */
  tickMs?: number;
  /** After a stall longer than this, the pump restarts its timeline instead of bursting to catch up. */
  maxLagMs?: number;
}

export interface FramePumpEvents {
  drain: [];
  ended: [];
  underflow: [];
}

/**
 * Feeds PCM to a WebRTC audio source at real time.
 *
 * The producer writes decoded PCM; the pump keeps at most `bufferMs` of it and emits one 10 ms frame per 10 ms of
 * wall-clock time. Volume is applied as frames leave, so changes take effect at once. During an underflow it sends
 * silence to keep the RTP stream steady, without advancing the playback position.
 */
export class FramePump extends EventEmitter<FramePumpEvents> {
  private readonly buffer = new PcmBuffer();
  private readonly highWater: number;
  private readonly lowWater: number;
  private readonly clock: Clock;
  private readonly tickMs: number;
  private readonly maxLagMs: number;
  private gain: number;
  private timer: unknown;
  private startedAt = 0;
  private sent = 0;
  private running = false;
  private ending = false;
  private finished = false;
  private stopped = false;
  private starved = false;
  private waiting = false;
  private played = 0;

  private readonly sink: FrameSink;

  constructor(sink: FrameSink, options: FramePumpOptions = {}) {
    super();
    this.sink = sink;
    this.highWater = bytesForMs(options.bufferMs ?? 5000);
    this.lowWater = Math.floor(this.highWater / 2);
    this.clock = options.clock ?? systemClock;
    this.tickMs = options.tickMs ?? 20;
    this.maxLagMs = options.maxLagMs ?? 200;
    this.gain = volumeGain(options.volume ?? 100);
  }

  /** Milliseconds of real audio sent so far, excluding underflow silence. */
  get positionMs() { return this.played * frameMs; }
  get bufferedMs() { return this.buffer.frames * frameMs; }
  get isRunning() { return this.running; }
  get isFinished() { return this.finished; }

  setVolume(volume: number) {
    this.gain = volumeGain(volume);
  }

  /** Queues PCM. Returns false when the buffer is full; wait for `drain` before writing more. */
  write(chunk: Buffer) {
    if (this.stopped || this.ending) return false;
    this.buffer.push(chunk);
    this.starved = false;
    if (this.buffer.length >= this.highWater) {
      this.waiting = true;
      return false;
    }
    return true;
  }

  /** Marks the end of input. `ended` fires once the buffered audio has been sent. */
  end() {
    if (this.stopped || this.ending) return;
    this.ending = true;
    if (this.running) this.schedule(0);
  }

  start() {
    if (this.running || this.stopped || this.finished) return;
    this.running = true;
    this.startedAt = this.clock.now();
    this.sent = 0;
    this.schedule(0);
  }

  pause() {
    if (!this.running) return;
    this.running = false;
    this.clock.clearTimeout(this.timer);
    this.timer = undefined;
  }

  /** Stops for good and drops buffered audio. */
  stop() {
    this.pause();
    this.stopped = true;
    this.buffer.clear();
    this.removeAllListeners();
  }

  /** Drops buffered audio, for example before resuming from a fresh stream. */
  flush() {
    this.buffer.clear();
    this.ending = false;
    this.finished = false;
    this.releaseWriter();
  }

  private schedule(delay: number) {
    this.clock.clearTimeout(this.timer);
    this.timer = this.clock.setTimeout(() => this.tick(), delay);
  }

  /** Sends every frame due since the timeline started. Public for deterministic tests. */
  tick() {
    if (!this.running) return;
    const now = this.clock.now();
    let due = Math.floor((now - this.startedAt) / frameMs) + 1 - this.sent;
    if (due * frameMs > this.maxLagMs) {
      // The event loop stalled; start a fresh timeline rather than flooding the encoder.
      this.startedAt = now;
      this.sent = 0;
      due = 1;
    }
    for (let index = 0; index < due && this.running; index++) this.sendFrame();
    if (this.running) this.schedule(this.tickMs);
  }

  private sendFrame() {
    let frame = this.buffer.read(this.ending);
    if (frame) {
      this.played++;
    } else if (this.ending) {
      this.finish();
      return;
    } else {
      if (!this.starved) {
        this.starved = true;
        this.emit("underflow");
      }
      frame = new Int16Array(frameSamples);
    }
    this.sent++;
    this.sink.onData({ samples: applyGain(frame, this.gain), sampleRate, bitsPerSample: 16, channelCount, numberOfFrames: frameSamples });
    this.releaseWriter();
  }

  private releaseWriter() {
    if (this.waiting && this.buffer.length <= this.lowWater) {
      this.waiting = false;
      this.emit("drain");
    }
  }

  private finish() {
    this.pause();
    this.finished = true;
    this.emit("ended");
  }
}
