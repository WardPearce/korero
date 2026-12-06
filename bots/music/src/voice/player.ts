import { EventEmitter } from "node:events";
import type { Logger } from "../utils/logger.ts";
import { spawnStream, terminate, type StreamProcess } from "../utils/process.ts";
import { describeFailure } from "../youtube/extractor.ts";
import type { TrackInfo } from "../youtube/types.ts";
import { FramePump, type Clock, type FrameSink } from "./audio-source.ts";
import { decoderArgs } from "./decoder.ts";

export interface PlaybackFailure {
  message: string;
  /** Where playback got to, so a retry can resume there. */
  positionMs: number;
  /** False when YouTube refused the video, so restarting would fail the same way. */
  retryable: boolean;
}

export interface PlayerEvents {
  /** The first decoded audio reached the buffer. */
  started: [];
  /** The track played to its end. */
  finished: [];
  failed: [PlaybackFailure];
}

export type Spawner = (command: string, args: readonly string[], input?: NodeJS.ReadableStream) => StreamProcess;

export interface PlayerOptions {
  /** The yt-dlp command and the arguments that write a track's audio to stdout. */
  source: { command: string; args(track: TrackInfo): string[] };
  ffmpeg: string;
  sink: FrameSink;
  logger: Logger;
  bufferMs?: number;
  volume?: number;
  clock?: Clock;
  spawn?: Spawner;
  /** Fail if no audio arrives this long after starting (extraction included). */
  startTimeoutMs?: number;
  /** Fail if the stream stops delivering audio this long while playing. */
  stallTimeoutMs?: number;
}

/** Streams ending this far short of the known duration are treated as cut off, not finished. */
const truncationToleranceMs = 5000;

interface Exit { code: number | null; signal: NodeJS.Signals | null }

/**
 * Plays one track at a time through `yt-dlp -o - | ffmpeg → PCM → FramePump → WebRTC`.
 *
 * Pausing stops the pump; the pipes then fill and both processes block, so nothing more is downloaded while paused.
 * Output is gated separately (`setOutputEnabled`) so a lost or muted voice connection holds the track in place.
 */
export class AudioPlayer extends EventEmitter<PlayerEvents> {
  private readonly options: PlayerOptions;
  private readonly spawn: Spawner;
  private pump?: FramePump;
  private processes: StreamProcess[] = [];
  private session = 0;
  private startMs = 0;
  private volume: number;
  private paused = false;
  private outputEnabled = true;
  private hasAudio = false;
  private track?: TrackInfo;
  private watchdog?: ReturnType<typeof setInterval>;
  private lastProgress = 0;

  constructor(options: PlayerOptions) {
    super();
    this.options = options;
    this.volume = options.volume ?? 100;
    this.spawn = options.spawn ?? spawnStream;
  }

  get positionMs() { return this.startMs + (this.pump?.positionMs ?? 0); }
  get isActive() { return Boolean(this.pump); }
  get isPaused() { return this.paused; }
  get bufferedMs() { return this.pump?.bufferedMs ?? 0; }

  play(track: TrackInfo, startMs = 0) {
    this.stop();
    const session = ++this.session;
    const current = () => session === this.session;
    this.track = track;
    this.startMs = startMs;
    this.paused = false;
    this.hasAudio = false;
    const pump = new FramePump(this.options.sink, { bufferMs: this.options.bufferMs, volume: this.volume, clock: this.options.clock });
    this.pump = pump;
    const source = this.spawn(this.options.source.command, this.options.source.args(track));
    const decoder = this.spawn(this.options.ffmpeg, decoderArgs(startMs), source.child.stdout!);
    this.processes = [source, decoder];
    const output = decoder.child.stdout!;
    const exits: { source?: Exit; decoder?: Exit } = {};
    let outputEnded = false;
    const settle = () => {
      if (!current() || !exits.source || !exits.decoder || !outputEnded) return;
      if (exits.source.code !== 0) {
        const failure = describeFailure(source.stderr.toString());
        this.fail(failure.message, failure.kind === "failed" || failure.kind === "timeout");
      } else if (exits.decoder.code !== 0) {
        this.fail(`FFmpeg stopped with ${exits.decoder.signal ?? `code ${exits.decoder.code}`}: ${decoder.stderr.toString().trim().split("\n").at(-1) || "no details"}`);
      } else {
        pump.end();
      }
    };
    this.lastProgress = Date.now();
    output.on("data", (chunk: Buffer) => {
      if (!current()) return;
      this.lastProgress = Date.now();
      if (!this.hasAudio) {
        this.hasAudio = true;
        this.updatePump();
        this.emit("started");
      }
      if (!pump.write(chunk)) output.pause();
    });
    pump.on("drain", () => output.resume());
    output.once("end", () => { outputEnded = true; settle(); });
    for (const [name, tool] of [["source", source], ["decoder", decoder]] as const) {
      tool.child.once("error", (error) => {
        if (current()) this.fail(`Could not start ${name === "source" ? "yt-dlp" : "FFmpeg"}: ${error.message}`);
      });
      tool.child.once("exit", (code, signal) => { exits[name] = { code, signal }; settle(); });
    }
    pump.on("ended", () => {
      if (!current()) return;
      const duration = (track.durationSeconds ?? 0) * 1000;
      if (duration && this.positionMs < duration - truncationToleranceMs) {
        this.fail(`The stream ended early at ${Math.round(this.positionMs / 1000)}s of ${track.durationSeconds}s.`);
        return;
      }
      this.cleanup();
      this.emit("finished");
    });
    pump.on("underflow", () => this.options.logger.debug("Audio buffer underflow", { positionMs: this.positionMs }));
    this.watchdog = setInterval(() => this.checkProgress(session), 2000);
    this.watchdog.unref?.();
  }

  /** Fails a stream that has stopped producing audio while it should be playing. Paused or gated time does not count. */
  private checkProgress(session: number) {
    if (session !== this.session || !this.pump) return;
    if (this.paused || !this.outputEnabled || this.pump.bufferedMs > 0 || this.pump.isFinished) {
      this.lastProgress = Date.now();
      return;
    }
    const limit = this.hasAudio ? this.options.stallTimeoutMs ?? 30_000 : this.options.startTimeoutMs ?? 90_000;
    if (Date.now() - this.lastProgress > limit) {
      this.fail(this.hasAudio ? "The stream stalled." : "The stream did not start in time.");
    }
  }

  pause() {
    this.paused = true;
    this.updatePump();
  }

  resume() {
    this.paused = false;
    this.lastProgress = Date.now();
    this.updatePump();
  }

  /** Gates frames on the voice connection being able to carry them. */
  setOutputEnabled(enabled: boolean) {
    this.outputEnabled = enabled;
    this.lastProgress = Date.now();
    this.updatePump();
  }

  setVolume(volume: number) {
    this.volume = volume;
    this.pump?.setVolume(volume);
  }

  stop() {
    this.session++;
    this.cleanup();
  }

  /** The pump runs only once audio has arrived, and only while neither paused nor gated off. */
  private updatePump() {
    const pump = this.pump;
    if (!pump) return;
    if (!this.paused && this.outputEnabled && this.hasAudio) pump.start();
    else pump.pause();
  }

  private fail(message: string, retryable = true) {
    const positionMs = this.positionMs;
    this.options.logger.warn("Playback failed", { track: this.track?.id, positionMs, error: message });
    this.stop();
    this.emit("failed", { message, positionMs, retryable });
  }

  private cleanup() {
    const { pump, processes } = this;
    this.pump = undefined;
    this.processes = [];
    this.hasAudio = false;
    clearInterval(this.watchdog);
    if (pump) {
      this.startMs += pump.positionMs;
      pump.stop();
    }
    for (const { child } of processes) void terminate(child);
  }
}
