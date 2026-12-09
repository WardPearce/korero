import { Semaphore } from "../utils/limits.ts";
import { errorMessage, type Logger } from "../utils/logger.ts";
import { ProcessError, run, type RunOptions, type RunResult } from "../utils/process.ts";
import type { PlayRequest } from "./input.ts";
import { clean, extractedTrack, MetadataError, trackInfo, type YtDlpInfo } from "./metadata.ts";
import type { TrackInfo } from "./types.ts";

export type Runner = (command: string, args: readonly string[], options?: RunOptions) => Promise<RunResult>;

export interface ExtractorOptions {
  ytDlp: string;
  deno: string;
  ffmpeg?: string;
  cookiesFile?: string;
  cacheDir?: string;
  timeoutMs: number;
  concurrency: number;
  logger: Logger;
  runner?: Runner;
}

export class ExtractionError extends Error {
  override name = "ExtractionError";
  readonly kind: "notFound" | "unavailable" | "blocked" | "failed" | "timeout" | "busy";

  constructor(message: string, kind: ExtractionError["kind"]) {
    super(message);
    this.kind = kind;
  }
}

/** A playlist's name and the tracks taken from it. */
export interface PlaylistInfo {
  title: string | null;
  tracks: TrackInfo[];
}

/** How far into a playlist to look for the video a `watch?v=…&list=…` link opened it at. */
export const scanLimit = 500;

/** Prefer Opus (no transcode of the codec family WebRTC uses), then any audio-only stream, then a muxed one. */
export const audioFormat = "bestaudio[acodec=opus]/bestaudio/best";

/** Turns yt-dlp's stderr into a short, user-safe explanation. */
export function describeFailure(stderr: string): ExtractionError {
  const line = stderr.split(/\r?\n/).reverse().find((entry) => entry.startsWith("ERROR:")) ?? "";
  const detail = line.replace(/^ERROR:\s*(\[[^\]]+\]\s*)?([A-Za-z0-9_-]{11}:\s*)?/, "").slice(0, 200);
  if (/not a bot|confirm your age|sign in to confirm|login required|members-only|private video|video is private/i.test(line)) {
    return new ExtractionError(`YouTube refused access: ${detail || "sign-in required"}.`, "blocked");
  }
  if (/video unavailable|not available|has been removed|does not exist|terminated|copyright/i.test(line)) {
    return new ExtractionError(`That video is unavailable: ${detail || "unavailable"}.`, "unavailable");
  }
  if (/requested format is not available|no video formats/i.test(line)) {
    return new ExtractionError("YouTube did not offer a playable audio format for that video.", "unavailable");
  }
  if (/js|javascript|challenge|n challenge|signature/i.test(line)) {
    return new ExtractionError("yt-dlp could not solve YouTube's player challenge. Update yt-dlp and yt-dlp-ejs.", "failed");
  }
  return new ExtractionError(detail ? `yt-dlp failed: ${detail}` : "yt-dlp failed to read that video.", "failed");
}

/**
 * Runs yt-dlp for metadata and stream URLs. Requests for the same target share one process, and at most
 * `concurrency` processes run at a time.
 */
export class YoutubeExtractor {
  private readonly inflight = new Map<string, Promise<unknown>>();
  private readonly slots: Semaphore;
  private readonly options: ExtractorOptions;
  private readonly runner: Runner;

  constructor(options: ExtractorOptions) {
    this.options = options;
    this.slots = new Semaphore(options.concurrency, 32);
    this.runner = options.runner ?? run;
  }

  /** Arguments shared by metadata and streaming runs. */
  baseArgs() {
    const { deno, cookiesFile, cacheDir, ffmpeg } = this.options;
    return [
      "--ignore-config", "--no-color", "--no-progress", "--socket-timeout", "15", "--retries", "3",
      "--js-runtimes", `deno:${deno}`,
      ...(ffmpeg ? ["--ffmpeg-location", ffmpeg] : []),
      ...(cacheDir ? ["--cache-dir", cacheDir] : ["--no-cache-dir"]),
      ...(cookiesFile ? ["--cookies", cookiesFile] : []),
    ];
  }

  private once<T>(key: string, task: () => Promise<T>): Promise<T> {
    const existing = this.inflight.get(key) as Promise<T> | undefined;
    if (existing) return existing;
    const promise = task().finally(() => this.inflight.delete(key));
    this.inflight.set(key, promise);
    return promise;
  }

  private async json(args: string[], signal?: AbortSignal): Promise<YtDlpInfo> {
    let result: RunResult;
    try {
      result = await this.slots.use(() => this.runner(this.options.ytDlp, [...this.baseArgs(), ...args],
        { timeoutMs: this.options.timeoutMs, signal, maxStdoutBytes: 32 * 1024 * 1024 }));
    } catch (error) {
      if (error instanceof ProcessError) {
        if (error.reason === "timeout") throw new ExtractionError("YouTube took too long to respond.", "timeout");
        if (error.reason === "aborted") throw new ExtractionError("Extraction was cancelled.", "failed");
        if (error.reason === "spawn") throw new ExtractionError(error.message, "failed");
        throw new ExtractionError(errorMessage(error), "failed");
      }
      if (error instanceof Error && /waiting/.test(error.message)) throw new ExtractionError(error.message, "busy");
      throw error;
    }
    if (result.code !== 0) {
      const failure = describeFailure(result.stderr);
      this.options.logger.warn("yt-dlp failed", { code: result.code, error: failure.message, stderr: result.stderr.slice(-1500) });
      throw failure;
    }
    try {
      return JSON.parse(result.stdout) as YtDlpInfo;
    } catch {
      throw new ExtractionError("yt-dlp returned output that is not JSON.", "failed");
    }
  }

  /** Checks one video, or finds the first search hit, and returns its metadata. Fails early for unplayable videos. */
  resolve(request: Extract<PlayRequest, { kind: "video" | "search" }>, signal?: AbortSignal): Promise<TrackInfo> {
    const target = request.kind === "video" ? request.url : request.target;
    return this.once(`resolve:${target}`, async () => {
      const info = await this.json(["-J", "--no-playlist", "-f", audioFormat, "--", target], signal);
      const entry = info._type === "playlist" ? info.entries?.find((item): item is YtDlpInfo => Boolean(item)) : info;
      if (!entry) throw new ExtractionError("No YouTube results matched that search.", "notFound");
      try {
        return extractedTrack(entry);
      } catch (error) {
        if (error instanceof MetadataError) throw new ExtractionError(error.message, "unavailable");
        throw error;
      }
    });
  }

  /**
   * Lists up to `limit` entries of a playlist without resolving their streams. With a `startId`, the list starts at
   * that video, which is looked for among the first `scanLimit` entries; when it is not there, the list starts at the
   * top and the caller decides what to do about the missing video.
   */
  playlist(request: Extract<PlayRequest, { kind: "playlist" }>, limit: number, signal?: AbortSignal): Promise<PlaylistInfo> {
    const scan = request.startId ? Math.max(limit, scanLimit) : limit;
    return this.once(`playlist:${request.url}:${request.startId ?? ""}:${limit}`, async () => {
      const info = await this.json(["-J", "--flat-playlist", "--playlist-items", `1:${scan}`, "--", request.url], signal);
      const tracks: TrackInfo[] = [];
      for (const entry of info.entries ?? []) {
        if (!entry || tracks.length >= scan) continue;
        try {
          tracks.push(trackInfo(entry));
        } catch {
          // Deleted or private entries come back without a usable ID.
        }
      }
      if (!tracks.length) throw new ExtractionError("That playlist has no playable videos.", "notFound");
      const start = Math.max(0, request.startId ? tracks.findIndex((track) => track.id === request.startId) : 0);
      return { title: clean(info.title), tracks: tracks.slice(start, start + limit) };
    });
  }

  /**
   * Arguments for a playback run: yt-dlp extracts again and writes the selected audio to stdout, using its own
   * downloader (which handles YouTube's chunked range requests) in the same session that signed the URL.
   */
  streamArgs(track: Pick<TrackInfo, "url">) {
    return [...this.baseArgs(), "--quiet", "--no-warnings", "--no-playlist", "--no-part", "--http-chunk-size", "10M",
      "-f", audioFormat, "-o", "-", "--", track.url];
  }

  get command() { return this.options.ytDlp; }

  /** The installed yt-dlp version, for startup diagnostics. */
  async version() {
    const result = await this.runner(this.options.ytDlp, ["--version"], { timeoutMs: 15_000 });
    if (result.code !== 0) throw new Error(`${this.options.ytDlp} --version failed`);
    return result.stdout.trim();
  }
}
