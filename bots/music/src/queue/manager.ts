import { EventEmitter } from "node:events";
import { errorMessage, type Logger } from "../utils/logger.ts";
import { bold, link, mention, rich, type Content, type Inline } from "../utils/rich.ts";
import type { AudioPlayer, PlaybackFailure } from "../voice/player.ts";
import type { PlaylistInfo, YoutubeExtractor } from "../youtube/extractor.ts";
import type { PlayRequest } from "../youtube/input.ts";
import type { TrackInfo } from "../youtube/types.ts";
import { TrackQueue, type AdvanceReason } from "./queue.ts";
import { type LoopMode, type PlayerState, type QueueEntry, type Requester, type StatusUpdate } from "./types.ts";

/** The voice side as the controller needs it. */
export interface VoiceLink {
  /** Joins the bot's channel if it is not already in one. */
  join(): Promise<void>;
  leave(): Promise<void>;
}

export interface ControllerOptions {
  player: Pick<AudioPlayer, "play" | "pause" | "resume" | "stop" | "setVolume" | "setOutputEnabled" | "positionMs" | "on">;
  extractor: Pick<YoutubeExtractor, "resolve" | "playlist">;
  voice: VoiceLink;
  announce: (content: Content) => void;
  logger: Logger;
  maxQueueSize: number;
  maxTrackDurationSeconds: number;
  maxPlaylistItems: number;
  volume: number;
  /** Restarts allowed per track after stream failures before it is skipped. */
  maxRecoveries?: number;
}

export interface ControllerEvents {
  state: [PlayerState];
  idle: [];
}

export class PlaybackError extends Error {
  override name = "PlaybackError";
}

export interface EnqueueResult {
  added: { track: TrackInfo; position: number }[];
  /** Tracks rejected for length or because they are live streams. */
  skipped: { track: TrackInfo; reason: string }[];
  /** Tracks that did not fit in the queue. */
  overflow: number;
  startsNow: boolean;
  /** The playlist's name, for playlist requests whose name YouTube gave. */
  playlistTitle?: string | null;
}

export interface EnqueueOptions {
  signal?: AbortSignal;
  /** When the request starts playback straight away, its first track reports starting (or failing) here. */
  status?: StatusUpdate;
}

export function formatDuration(seconds: number | null) {
  if (seconds === null || !Number.isFinite(seconds)) return "live";
  const whole = Math.max(0, Math.floor(seconds));
  const hours = Math.floor(whole / 3600);
  const minutes = Math.floor((whole % 3600) / 60);
  const rest = String(whole % 60).padStart(2, "0");
  return hours ? `${hours}:${String(minutes).padStart(2, "0")}:${rest}` : `${minutes}:${rest}`;
}

export function describeTrack(track: TrackInfo) {
  const by = track.artist ?? (track.uploader ? `uploaded by ${track.uploader}` : null);
  return `${track.title}${by ? ` — ${by}` : ""} [${formatDuration(track.durationSeconds)}]`;
}

/** A track for a rich message: the title in bold linking to the video, then who made it and its length. */
export function trackInline(track: TrackInfo): Inline[] {
  const by = track.artist ?? (track.uploader ? `uploaded by ${track.uploader}` : null);
  return [link(track.url, bold(track.title)), `${by ? ` — ${by}` : ""} [${formatDuration(track.durationSeconds)}]`];
}

/**
 * Owns the queue and drives the player: resolving tracks, advancing, looping, recovering failed streams and
 * holding playback while the voice connection cannot carry audio.
 */
export class MusicController extends EventEmitter<ControllerEvents> {
  readonly queue: TrackQueue;
  private readonly options: ControllerOptions;
  private readonly maxRecoveries: number;
  private current: PlayerState = "idle";
  private generation = 0;
  private volumeLevel: number;
  private userPaused = false;
  private voiceReady = false;
  private lastError: string | null = null;
  private started = false;
  /** The entry whose "Now playing" notice waits for its first audio. */
  private announcing: QueueEntry | null = null;
  /** Set while the first track is joining voice, so a second request queues behind it instead of starting too. */
  private beginning?: Promise<void>;

  constructor(options: ControllerOptions) {
    super();
    this.options = options;
    this.queue = new TrackQueue(options.maxQueueSize);
    this.maxRecoveries = options.maxRecoveries ?? 2;
    this.volumeLevel = options.volume;
    options.player.setVolume(options.volume);
    options.player.setOutputEnabled(false);
    options.player.on("started", () => this.onStarted());
    options.player.on("finished", () => this.next("finished"));
    options.player.on("failed", (failure) => void this.onFailed(failure));
  }

  get state() { return this.current; }
  get volume() { return this.volumeLevel; }
  get loop(): LoopMode { return this.queue.loop; }
  get error() { return this.lastError; }
  get positionMs() { return this.options.player.positionMs; }
  /** Whether there is a current track, playing or held. */
  get active() { return this.queue.current !== null; }

  private setState(state: PlayerState) {
    if (state === this.current) return;
    this.current = state;
    this.emit("state", state);
  }

  /** Validates, resolves and queues a request. Starts playback when nothing is playing. */
  async enqueue(request: PlayRequest, requester: Requester, { signal, status }: EnqueueOptions = {}): Promise<EnqueueResult> {
    if (this.queue.space === 0) throw new PlaybackError(`The queue is full (${this.queue.maxSize} tracks). Remove some or wait.`);
    let playlist: PlaylistInfo | null = null;
    let candidates: TrackInfo[];
    if (request.kind === "playlist") {
      playlist = await this.playlist(request, signal);
      candidates = playlist.tracks;
    } else {
      candidates = [await this.options.extractor.resolve(request, signal)];
    }
    const skipped: EnqueueResult["skipped"] = [];
    const accepted = candidates.filter((track) => {
      const reason = this.rejection(track);
      if (reason) skipped.push({ track, reason });
      return !reason;
    });
    if (!accepted.length) {
      throw new PlaybackError(skipped.length === 1 ? `Can't queue ${skipped[0]!.track.title}: ${skipped[0]!.reason}.` : "None of those tracks can be played here.");
    }
    if (this.queue.space === 0) throw new PlaybackError(`The queue is full (${this.queue.maxSize} tracks).`);
    const added = this.queue.add(accepted, requester);
    const startsNow = !this.queue.current && !this.beginning;
    const result: EnqueueResult = {
      added: added.map(({ entry, position }) => ({ track: entry.track, position: startsNow ? position - 1 : position })),
      skipped, overflow: accepted.length - added.length, startsNow,
      ...(playlist ? { playlistTitle: playlist.title } : {}),
    };
    if (startsNow) {
      if (status && added[0]) added[0].entry.status = status;
      this.beginning = this.begin().finally(() => { this.beginning = undefined; });
      await this.beginning;
    }
    return result;
  }

  private async playlist(request: Extract<PlayRequest, { kind: "playlist" }>, signal?: AbortSignal) {
    const limit = Math.min(this.options.maxPlaylistItems, this.queue.space);
    if (limit <= 0) throw new PlaybackError(this.options.maxPlaylistItems === 0 ? "Playlists are disabled on this bot." : "The queue is full.");
    const playlist = await this.options.extractor.playlist(request, limit, signal);
    // The link named a video the playlist listing did not reach (or no longer has): play that video first anyway.
    if (request.startId && playlist.tracks[0]?.id !== request.startId) {
      try {
        const first = await this.options.extractor.resolve({ kind: "video", id: request.startId, url: `https://www.youtube.com/watch?v=${request.startId}` }, signal);
        playlist.tracks = [first, ...playlist.tracks.filter((track) => track.id !== first.id)].slice(0, limit);
      } catch (error) {
        this.options.logger.info("The video a playlist link opened at could not be resolved", { id: request.startId, error: errorMessage(error) });
      }
    }
    return playlist;
  }

  private rejection(track: TrackInfo) {
    if (track.isLive) return "live streams are not supported";
    const max = this.options.maxTrackDurationSeconds;
    if (track.durationSeconds !== null && track.durationSeconds > max) return `it is longer than the ${formatDuration(max)} limit`;
    return null;
  }

  /** Joins voice and starts the first queued track. */
  private async begin() {
    try {
      await this.options.voice.join();
    } catch (error) {
      this.queue.reset();
      this.setState("idle");
      throw new PlaybackError(`I couldn't join the voice channel: ${errorMessage(error)}`);
    }
    this.next(null);
  }

  /** Moves to the next entry (or the first, with `reason` null) and starts it. */
  private next(reason: AdvanceReason | null) {
    this.generation++;
    this.options.player.stop();
    this.userPaused = false;
    const previous = this.queue.current;
    const entry = reason === null ? this.queue.advance("skipped") : this.queue.advance(reason);
    if (!entry) {
      this.setState("idle");
      this.emit("idle");
      return;
    }
    this.start(entry, 0, entry !== previous);
  }

  /** Starts an entry. yt-dlp extracts and streams in one run, so every start (and restart) uses a fresh stream URL. */
  private start(entry: QueueEntry, startMs: number, announce = false) {
    this.started = false;
    this.setState("extracting");
    this.lastError = null;
    this.options.player.setOutputEnabled(this.voiceReady);
    this.options.player.play(entry.track, startMs);
    if (this.userPaused) this.options.player.pause();
    this.announcing = announce ? entry : null;
  }

  private onStarted() {
    this.started = true;
    const entry = this.announcing;
    this.announcing = null;
    if (entry && entry === this.queue.current) {
      this.notify(entry, ["▶️ Now playing: ", ...trackInline(entry.track), " · requested by ", mention(entry.requestedBy)]);
    }
    this.showPlayback();
  }

  /** News about an entry: into the play command's message the first time, if it asked, otherwise a new notice. */
  private notify(entry: QueueEntry, line: Inline[]) {
    const status = entry.status;
    entry.status = undefined;
    if (status) status(line);
    else this.options.announce(rich(line));
  }

  /** Once audio is flowing: paused, playing, or buffering while the voice connection cannot carry it yet. */
  private showPlayback() {
    if (!this.started || !this.queue.current) return;
    this.setState(this.userPaused ? "paused" : this.voiceReady ? "playing" : "buffering");
  }

  private onFailed(failure: PlaybackFailure) {
    const entry = this.queue.current;
    if (!entry) return;
    const generation = ++this.generation;
    // Restart where it stopped, unless YouTube itself refuses the video.
    if (failure.retryable && entry.recoveries < this.maxRecoveries) {
      entry.recoveries++;
      this.options.logger.info("Restarting the stream", { id: entry.track.id, attempt: entry.recoveries, positionMs: failure.positionMs });
      this.setState("extracting");
      setTimeout(() => {
        if (generation === this.generation && this.queue.current === entry) this.start(entry, failure.positionMs);
      }, 1000 * entry.recoveries);
      return;
    }
    this.lastError = failure.message;
    this.setState("error");
    this.notify(entry, ["⚠️ Couldn't play ", bold(entry.track.title), `: ${failure.message.replace(/\.?$/, ".")} Moving on.`]);
    this.next("failed");
  }

  /** Reports whether the bot can currently publish audio in its voice channel. */
  setVoiceReady(ready: boolean) {
    this.voiceReady = ready;
    this.options.player.setOutputEnabled(ready);
    this.showPlayback();
  }

  skip() {
    const skipped = this.queue.current;
    if (!skipped) return null;
    this.next("skipped");
    return skipped;
  }

  pause() {
    if (!this.queue.current || this.userPaused) return false;
    this.userPaused = true;
    this.options.player.pause();
    this.showPlayback();
    return true;
  }

  resume() {
    if (!this.queue.current || !this.userPaused) return false;
    this.userPaused = false;
    this.options.player.resume();
    this.showPlayback();
    return true;
  }

  get paused() { return this.userPaused; }

  /** Stops playback and clears the queue. */
  stop() {
    this.setState("stopping");
    this.generation++;
    this.options.player.stop();
    this.queue.reset();
    this.userPaused = false;
    this.setState("idle");
    this.emit("idle");
  }

  setVolume(volume: number) {
    if (!Number.isInteger(volume) || volume < 0 || volume > 100) throw new PlaybackError("Volume must be a whole number from 0 to 100.");
    this.volumeLevel = volume;
    this.options.player.setVolume(volume);
  }

  setLoop(mode: LoopMode) {
    this.queue.setLoop(mode);
  }

  shuffle() {
    this.queue.shuffle();
    return this.queue.length;
  }

  remove(position: number) {
    return this.queue.remove(position);
  }

  clear() {
    return this.queue.clear();
  }

  /** Stops, clears and leaves voice. */
  async leave() {
    this.stop();
    await this.options.voice.leave();
  }
}
