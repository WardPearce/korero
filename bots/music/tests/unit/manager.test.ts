import assert from "node:assert/strict";
import { describe, it, mock } from "node:test";
import { describeTrack, formatDuration } from "../../src/queue/manager.ts";
import { rich } from "../../src/utils/rich.ts";
import { ExtractionError } from "../../src/youtube/extractor.ts";
import { controllerFixture, requester, searchFor, track } from "./helpers.ts";

const tick = () => new Promise((done) => setImmediate(done));

describe("MusicController", () => {
  it("joins voice and plays immediately when idle, announcing once audio starts", async () => {
    const { controller, player, extractor, announcements, voice } = controllerFixture();
    extractor.tracks.set("song", track("song"));
    const result = await controller.enqueue(searchFor("song"), requester);
    assert.equal(result.startsNow, true);
    assert.equal(voice.joins, 1);
    assert.deepEqual(player.calls, ["play song @0"]);
    assert.equal(controller.state, "extracting");
    assert.deepEqual(announcements, []);
    player.emit("started");
    assert.match(announcements[0]!, /^▶️ Now playing: song — uploaded by Uploader \[3:00\] · requested by @Ana$/);
    assert.equal(controller.state, "buffering", "voice is not ready yet");
    controller.setVoiceReady(true);
    assert.equal(controller.state, "playing");
    assert.equal(player.outputEnabled, true);
  });

  it("queues behind the current track and reports the position", async () => {
    const { controller, extractor } = controllerFixture();
    extractor.tracks.set("one", track("one"));
    extractor.tracks.set("two", track("two"));
    await controller.enqueue(searchFor("one"), requester);
    const result = await controller.enqueue(searchFor("two"), requester);
    assert.equal(result.startsNow, false);
    assert.equal(result.added[0]?.position, 1);
  });

  it("does not start twice when two requests arrive while idle", async () => {
    const { controller, player, extractor } = controllerFixture();
    extractor.tracks.set("one", track("one"));
    extractor.tracks.set("two", track("two"));
    await Promise.all([controller.enqueue(searchFor("one"), requester), controller.enqueue(searchFor("two"), requester)]);
    assert.deepEqual(player.calls, ["play one @0"]);
    assert.deepEqual(controller.queue.upcoming.map((entry) => entry.track.title), ["two"]);
  });

  it("rejects tracks over the duration limit and live streams", async () => {
    const { controller, extractor, player } = controllerFixture({ maxTrackDurationSeconds: 300 });
    extractor.tracks.set("long", track("long", 301));
    extractor.tracks.set("live", track("live", null, { isLive: true }));
    await assert.rejects(controller.enqueue(searchFor("long"), requester), /longer than the 5:00 limit/);
    await assert.rejects(controller.enqueue(searchFor("live"), requester), /live streams are not supported/);
    assert.deepEqual(player.calls, []);
  });

  it("enforces the queue size", async () => {
    const { controller, extractor } = controllerFixture({ maxQueueSize: 1 });
    extractor.tracks.set("a", track("a"));
    await controller.enqueue(searchFor("a"), requester);
    await controller.enqueue(searchFor("a"), requester);
    await assert.rejects(controller.enqueue(searchFor("a"), requester), /queue is full/);
  });

  it("adds a playlist up to the configured limit and skips over-long entries", async () => {
    const { controller, extractor } = controllerFixture({ maxTrackDurationSeconds: 300 });
    extractor.playlistTracks = [track("a"), track("b", 999), track("c"), track("d")];
    const result = await controller.enqueue({ kind: "playlist", id: "PLx", url: "https://www.youtube.com/playlist?list=PLx" }, requester);
    assert.equal(result.added.length, 2);
    assert.equal(result.skipped.length, 1);
    assert.equal(controller.queue.current?.track.title, "a");
  });

  it("puts the video a playlist link opened at first when the listing did not reach it", async () => {
    const { controller, extractor } = controllerFixture();
    extractor.playlistTracks = [track("a"), track("b"), track("c")];
    extractor.tracks.set("zzzzzzzzzzz", track("zzzzzzzzzzz"));
    const result = await controller.enqueue({ kind: "playlist", id: "PLx", url: "https://www.youtube.com/playlist?list=PLx", startId: "zzzzzzzzzzz" }, requester);
    assert.deepEqual(result.added.map(({ track }) => track.title), ["zzzzzzzzzzz", "a", "b"]);
    assert.equal(result.playlistTitle, "Mixtape");
  });

  it("reports the first track's start and failure through the request's status instead of announcing", async () => {
    const { controller, player, extractor, announcements } = controllerFixture({ maxRecoveries: 0 });
    extractor.tracks.set("a", track("a"));
    extractor.tracks.set("b", track("b"));
    const status: string[] = [];
    await controller.enqueue(searchFor("a"), requester, { status: (line) => status.push(rich(line).text) });
    await controller.enqueue(searchFor("b"), requester, { status: (line) => status.push(rich(line).text) });
    player.emit("started");
    assert.deepEqual(status, ["▶️ Now playing: a — uploaded by Uploader [3:00] · requested by @Ana"]);
    assert.deepEqual(announcements, []);
    player.emit("finished");
    player.emit("started");
    assert.equal(status.length, 1, "a queued request answers when queued; its start is a new notice");
    assert.match(announcements[0]!, /^▶️ Now playing: b/);
  });

  it("advances when a track finishes and goes idle at the end", async () => {
    const { controller, player, extractor } = controllerFixture();
    extractor.tracks.set("a", track("a"));
    extractor.tracks.set("b", track("b"));
    await controller.enqueue(searchFor("a"), requester);
    await controller.enqueue(searchFor("b"), requester);
    let idle = 0;
    controller.on("idle", () => idle++);
    player.emit("finished");
    assert.equal(player.playing?.track.title, "b");
    player.emit("finished");
    assert.equal(controller.state, "idle");
    assert.equal(idle, 1);
  });

  it("repeats with track loop without re-announcing", async () => {
    const { controller, player, extractor, announcements } = controllerFixture();
    extractor.tracks.set("a", track("a"));
    await controller.enqueue(searchFor("a"), requester);
    player.emit("started");
    controller.setLoop("track");
    player.emit("finished");
    player.emit("started");
    assert.deepEqual(player.calls.filter((call) => call.startsWith("play")), ["play a @0", "play a @0"]);
    assert.equal(announcements.filter((text) => text.startsWith("▶️ Now playing")).length, 1);
  });

  it("restarts a failed stream at the same position, then gives up and moves on", async () => {
    mock.timers.enable({ apis: ["setTimeout"] });
    try {
      const { controller, player, extractor, announcements } = controllerFixture({ maxRecoveries: 1 });
      extractor.tracks.set("a", track("a"));
      extractor.tracks.set("b", track("b"));
      await controller.enqueue(searchFor("a"), requester);
      await controller.enqueue(searchFor("b"), requester);
      player.emit("failed", { message: "The stream stalled.", positionMs: 42_000, retryable: true });
      mock.timers.tick(1000);
      assert.equal(player.calls.at(-1), "play a @42000");
      player.emit("failed", { message: "The stream stalled.", positionMs: 50_000, retryable: true });
      assert.equal(player.playing?.track.title, "b");
      assert.match(announcements.at(-1)!, /Couldn't play a: The stream stalled\. Moving on\./);
    } finally {
      mock.timers.reset();
    }
  });

  it("does not retry a video YouTube refuses", async () => {
    const { controller, player, extractor } = controllerFixture();
    extractor.tracks.set("a", track("a"));
    extractor.tracks.set("b", track("b"));
    await controller.enqueue(searchFor("a"), requester);
    await controller.enqueue(searchFor("b"), requester);
    player.emit("failed", { message: "That video is unavailable", positionMs: 0, retryable: false });
    assert.equal(player.playing?.track.title, "b");
  });

  it("pauses, resumes, skips and stops", async () => {
    const { controller, player, extractor } = controllerFixture();
    extractor.tracks.set("a", track("a"));
    extractor.tracks.set("b", track("b"));
    await controller.enqueue(searchFor("a"), requester);
    await controller.enqueue(searchFor("b"), requester);
    player.emit("started");
    controller.setVoiceReady(true);
    assert.equal(controller.pause(), true);
    assert.equal(controller.pause(), false);
    assert.equal(controller.state, "paused");
    assert.equal(controller.resume(), true);
    assert.equal(controller.state, "playing");
    assert.equal(controller.skip()?.track.title, "a");
    assert.equal(player.playing?.track.title, "b");
    controller.stop();
    assert.equal(controller.state, "idle");
    assert.equal(controller.queue.isEmpty, true);
    assert.equal(player.playing, undefined);
  });

  it("bounds the volume", () => {
    const { controller, player } = controllerFixture();
    assert.equal(player.volume, 40);
    controller.setVolume(0);
    controller.setVolume(100);
    assert.equal(player.volume, 100);
    for (const bad of [-1, 101, 50.5, Number.NaN]) assert.throws(() => controller.setVolume(bad), /0 to 100/);
  });

  it("drops the queue and reports when voice cannot be joined", async () => {
    const { controller, extractor, voice } = controllerFixture();
    extractor.tracks.set("a", track("a"));
    voice.fail = new Error("FORBIDDEN");
    await assert.rejects(controller.enqueue(searchFor("a"), requester), /couldn't join the voice channel/);
    assert.equal(controller.queue.isEmpty, true);
  });

  it("passes extraction errors through unchanged", async () => {
    const { controller, extractor } = controllerFixture();
    extractor.failure = new ExtractionError("No YouTube results matched that search.", "notFound");
    await assert.rejects(controller.enqueue(searchFor("zzz"), requester), ExtractionError);
    await tick();
    assert.equal(controller.state, "idle");
  });

  it("leaves voice after stopping", async () => {
    const { controller, voice } = controllerFixture();
    await controller.leave();
    assert.equal(voice.leaves, 1);
  });
});

describe("track formatting", () => {
  it("formats durations", () => {
    assert.equal(formatDuration(5), "0:05");
    assert.equal(formatDuration(3599), "59:59");
    assert.equal(formatDuration(3661), "1:01:01");
    assert.equal(formatDuration(null), "live");
  });

  it("credits the artist when known and the uploader otherwise", () => {
    assert.equal(describeTrack(track("Song", 61, { artist: "Band" })), "Song — Band [1:01]");
    assert.equal(describeTrack(track("Song", 61)), "Song — uploaded by Uploader [1:01]");
    assert.equal(describeTrack(track("Song", 61, { uploader: null })), "Song [1:01]");
  });
});
