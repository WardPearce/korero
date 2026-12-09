import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { silentLogger } from "../../src/utils/logger.ts";
import { ProcessError, type RunOptions, type RunResult } from "../../src/utils/process.ts";
import { audioFormat as formatSelector, describeFailure, ExtractionError, scanLimit, YoutubeExtractor, type Runner } from "../../src/youtube/extractor.ts";
import { parsePlayInput } from "../../src/youtube/input.ts";
import { extractedTrack, trackInfo } from "../../src/youtube/metadata.ts";

const video = {
  id: "dQw4w9WgXcQ", title: "Never Gonna Give You Up", channel: "Rick Astley", uploader: "Rick Astley", duration: 212.4,
  thumbnail: "https://i.ytimg.com/vi/dQw4w9WgXcQ/maxresdefault.jpg", webpage_url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
  live_status: "not_live", format_id: "251", acodec: "opus", vcodec: "none", abr: 129.5, protocol: "https",
  url: "https://rr1---sn.googlevideo.com/videoplayback?expire=1800000000&sig=SECRET", http_headers: { "User-Agent": "x" },
};

const ok = (value: unknown): RunResult => ({ code: 0, signal: null, stdout: JSON.stringify(value), stderr: "" });
const failed = (stderr: string): RunResult => ({ code: 1, signal: null, stdout: "", stderr });

function extractor(runner: Runner, concurrency = 2) {
  const calls: { command: string; args: readonly string[]; options?: RunOptions }[] = [];
  const instance = new YoutubeExtractor({ ytDlp: "yt-dlp", deno: "/usr/bin/deno", ffmpeg: "ffmpeg", timeoutMs: 5000, concurrency,
    logger: silentLogger, runner: (command, args, options) => { calls.push({ command, args, options }); return runner(command, args, options); } });
  return { instance, calls };
}

const request = (text: string) => parsePlayInput(text, 200) as Extract<ReturnType<typeof parsePlayInput>, { kind: "video" | "search" }>;

describe("YoutubeExtractor", () => {
  it("extracts a video with safe arguments and no shell", async () => {
    const { instance, calls } = extractor(async () => ok(video));
    const track = await instance.resolve(request("https://youtu.be/dQw4w9WgXcQ"));
    assert.equal(track.title, "Never Gonna Give You Up");
    assert.equal(track.durationSeconds, 212);
    assert.deepEqual(track.format, { formatId: "251", codec: "opus", bitrateKbps: 130, protocol: "https" });
    assert.equal(JSON.stringify(track).includes("SECRET"), false, "signed stream URLs are not kept");
    const args = calls[0]!.args;
    assert.deepEqual(args.slice(-2), ["--", "https://www.youtube.com/watch?v=dQw4w9WgXcQ"]);
    assert.ok(args.includes("--ignore-config") && args.includes("--no-playlist") && args.includes("-J"));
    assert.equal(args[args.indexOf("--js-runtimes") + 1], "deno:/usr/bin/deno");
    assert.equal(args[args.indexOf("-f") + 1], formatSelector);
    assert.equal(calls[0]!.options?.timeoutMs, 5000);
  });

  it("returns the first search hit", async () => {
    const { instance, calls } = extractor(async () => ok({ _type: "playlist", entries: [video] }));
    const track = await instance.resolve(request("rick astley"));
    assert.equal(track.id, "dQw4w9WgXcQ");
    assert.equal(calls[0]!.args.at(-1), "ytsearch1:rick astley");
  });

  it("reports when a search finds nothing", async () => {
    const { instance } = extractor(async () => ok({ _type: "playlist", entries: [] }));
    await assert.rejects(instance.resolve(request("zzzz")), (error: ExtractionError) => error.kind === "notFound");
  });

  it("explains yt-dlp failures without leaking internals", async () => {
    const { instance } = extractor(async () => failed("WARNING: x\nERROR: [youtube] dQw4w9WgXcQ: Video unavailable. This video is private\n"));
    await assert.rejects(instance.resolve(request("https://youtu.be/dQw4w9WgXcQ")),
      (error: ExtractionError) => error.kind === "blocked" && /refused access/.test(error.message));
  });

  it("rejects output without a usable ID or audio format", async () => {
    for (const bad of [{ title: "no id" }, { ...video, id: "../../etc" }, { ...video, format_id: undefined }]) {
      const { instance } = extractor(async () => ok(bad));
      await assert.rejects(instance.resolve(request("https://youtu.be/dQw4w9WgXcQ")), ExtractionError);
    }
    const { instance } = extractor(async () => ({ code: 0, signal: null, stdout: "not json", stderr: "" }));
    await assert.rejects(instance.resolve(request("https://youtu.be/dQw4w9WgXcQ")), /not JSON/);
  });

  it("maps timeouts and missing binaries to clear errors", async () => {
    const timeout = extractor(async () => { throw new ProcessError("yt-dlp timed out", "timeout"); });
    await assert.rejects(timeout.instance.resolve(request("x")), (error: ExtractionError) => error.kind === "timeout");
    const missing = extractor(async () => { throw new ProcessError("yt-dlp is not installed or not on PATH", "spawn"); });
    await assert.rejects(missing.instance.resolve(request("x")), /not installed/);
  });

  it("shares one process between identical concurrent requests", async () => {
    let release!: () => void;
    const gate = new Promise<void>((done) => { release = done; });
    const { instance, calls } = extractor(async () => { await gate; return ok(video); });
    const both = Promise.all([instance.resolve(request("same words")), instance.resolve(request("same words"))]);
    release();
    const [a, b] = await both;
    assert.equal(a, b);
    assert.equal(calls.length, 1);
  });

  it("limits concurrent yt-dlp processes", async () => {
    let running = 0;
    let peak = 0;
    const { instance } = extractor(async () => {
      running++;
      peak = Math.max(peak, running);
      await new Promise((done) => setTimeout(done, 20));
      running--;
      return ok(video);
    }, 2);
    await Promise.all(["a", "b", "c", "d", "e"].map((query) => instance.resolve(request(query))));
    assert.equal(peak, 2);
  });

  it("lists a bounded flat playlist and skips unusable entries", async () => {
    const { instance, calls } = extractor(async () => ok({ _type: "playlist", title: "Road\u0000trip", entries: [
      { id: "aaaaaaaaaaa", title: "A", duration: 10 }, null, { id: "[Deleted]", title: "gone" }, { id: "bbbbbbbbbbb", title: "B", duration: 20 },
    ] }));
    const { title, tracks } = await instance.playlist({ kind: "playlist", id: "PLx", url: "https://www.youtube.com/playlist?list=PLx" }, 5);
    assert.equal(title, "Road trip");
    assert.deepEqual(tracks.map((track) => track.title), ["A", "B"]);
    const args = calls[0]!.args;
    assert.ok(args.includes("--flat-playlist"));
    assert.equal(args[args.indexOf("--playlist-items") + 1], "1:5");
  });

  it("starts a playlist at the video a watch link opened it at", async () => {
    const entries = ["a", "b", "c", "d", "e"].map((letter) => ({ id: letter.repeat(11), title: letter.toUpperCase() }));
    const { instance, calls } = extractor(async () => ok({ _type: "playlist", entries }));
    const request = { kind: "playlist", id: "PLx", url: "https://www.youtube.com/playlist?list=PLx" } as const;
    const { tracks } = await instance.playlist({ ...request, startId: "ccccccccccc" }, 2);
    assert.deepEqual(tracks.map((track) => track.title), ["C", "D"]);
    const args = calls[0]!.args;
    assert.equal(args[args.indexOf("--playlist-items") + 1], `1:${scanLimit}`);
    // Not in the listing: start from the top and let the controller add the video.
    const missing = await instance.playlist({ ...request, startId: "zzzzzzzzzzz" }, 2);
    assert.deepEqual(missing.tracks.map((track) => track.title), ["A", "B"]);
  });

  it("builds streaming arguments that write audio to stdout for the canonical URL", () => {
    const { instance } = extractor(async () => ok(video));
    const args = instance.streamArgs({ url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ" });
    assert.deepEqual(args.slice(-4), ["-o", "-", "--", "https://www.youtube.com/watch?v=dQw4w9WgXcQ"]);
    assert.ok(args.includes("--no-playlist"));
  });
});

describe("describeFailure", () => {
  it("classifies common yt-dlp errors", () => {
    assert.equal(describeFailure("ERROR: [youtube] x: Sign in to confirm you’re not a bot").kind, "blocked");
    assert.equal(describeFailure("ERROR: [youtube] dQw4w9WgXcQ: Video unavailable").kind, "unavailable");
    assert.equal(describeFailure("ERROR: [youtube] x: Requested format is not available").kind, "unavailable");
    assert.match(describeFailure("ERROR: n challenge solving failed").message, /Update yt-dlp and yt-dlp-ejs/);
    assert.equal(describeFailure("").kind, "failed");
  });
});

describe("metadata", () => {
  it("prefers credited artists and strips auto-generated channel suffixes", () => {
    const track = trackInfo({ ...video, artists: ["Artist A", "Artist B"], track: "Song", channel: "Artist A - Topic" });
    assert.equal(track.title, "Song");
    assert.equal(track.artist, "Artist A, Artist B");
    assert.equal(track.uploader, "Artist A");
  });

  it("does not assume the uploader is the artist", () => {
    assert.equal(trackInfo(video).artist, null);
  });

  it("fills missing metadata safely", () => {
    const track = trackInfo({ id: "aaaaaaaaaaa", thumbnail: "http://insecure/x.jpg", title: "  bad\u0007title " });
    assert.equal(track.title, "bad title");
    assert.equal(track.durationSeconds, null);
    assert.equal(track.thumbnail, null);
    assert.equal(track.uploader, null);
    assert.equal(track.url, "https://www.youtube.com/watch?v=aaaaaaaaaaa");
  });

  it("marks live and upcoming streams", () => {
    assert.equal(trackInfo({ ...video, live_status: "is_live" }).isLive, true);
    assert.equal(trackInfo({ ...video, is_live: true }).isLive, true);
  });

  it("finds the audio part of a merged format", () => {
    const merged = { ...video, format_id: "137+251", requested_formats: [
      { format_id: "137", acodec: "none", vcodec: "avc1" }, { format_id: "251", acodec: "opus", abr: 128, protocol: "https" }] };
    assert.equal(extractedTrack(merged).format?.formatId, "251");
  });
});
