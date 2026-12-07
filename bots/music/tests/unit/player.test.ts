import assert from "node:assert/strict";
import type { ChildProcess } from "node:child_process";
import { describe, it } from "node:test";
import { silentLogger } from "../../src/utils/logger.ts";
import { spawnStream } from "../../src/utils/process.ts";
import { AudioPlayer, type PlaybackFailure, type Spawner } from "../../src/voice/player.ts";
import { frameBytes } from "../../src/voice/pcm.ts";
import type { AudioData } from "../../src/voice/wrtc.ts";
import { track } from "./helpers.ts";

/** A source script for `node -e`: writes `frames` 10 ms PCM frames of value 1000, then optionally fails. */
const source = (frames: number, { exit = 0, stderr = "", hang = false } = {}) => `
  const frame = Buffer.alloc(${frameBytes}); for (let i = 0; i < frame.length; i += 2) frame.writeInt16LE(1000, i);
  let left = ${frames};
  const write = () => { while (left > 0) { left--; if (!process.stdout.write(frame)) return process.stdout.once("drain", write); }
    if (${hang}) return setInterval(() => {}, 1000);
    process.stderr.write(${JSON.stringify(stderr)}); process.stdout.end(() => process.exit(${exit})); };
  write();`;

function fixture(script: string) {
  const frames: AudioData[] = [];
  const children: ChildProcess[] = [];
  // The decoder is `cat`, so the PCM passes through unchanged; the pipeline and process handling are real.
  const spawn: Spawner = (command, _args, input) => {
    const started = command === "fake-yt-dlp" ? spawnStream(process.execPath, ["-e", script]) : spawnStream("cat", [], input);
    children.push(started.child);
    return started;
  };
  const player = new AudioPlayer({ source: { command: "fake-yt-dlp", args: () => [] }, ffmpeg: "ffmpeg", sink: { onData: (data) => frames.push(data) },
    logger: silentLogger, spawn, bufferMs: 500 });
  const outcome = new Promise<{ finished: true } | PlaybackFailure>((resolve) => {
    player.once("finished", () => resolve({ finished: true }));
    player.once("failed", resolve);
  });
  return { player, frames, children, outcome };
}

const exited = (child: ChildProcess) => child.exitCode !== null || child.signalCode !== null
  ? Promise.resolve() : new Promise<void>((done) => child.once("exit", () => done()));

describe("AudioPlayer", () => {
  it("plays a stream to the end at real time and reports finished", async () => {
    const { player, frames, outcome } = fixture(source(30));
    let started = 0;
    player.on("started", () => started++);
    const begin = Date.now();
    player.play(track("t", null));
    assert.deepEqual(await outcome, { finished: true });
    assert.equal(started, 1);
    assert.equal(frames.filter((frame) => frame.samples[0] !== 0).length, 30);
    assert.ok(Date.now() - begin >= 250, "300 ms of audio took at least ~300 ms to send");
    assert.equal(player.isActive, false);
  });

  it("reports a yt-dlp failure with its message and no retry when YouTube refuses the video", async () => {
    const { player, outcome } = fixture(source(0, { exit: 1, stderr: "ERROR: [youtube] abcdefghijk: Video unavailable\n" }));
    player.play(track("t"));
    const failure = await outcome as PlaybackFailure;
    assert.match(failure.message, /That video is unavailable/);
    assert.equal(failure.retryable, false);
  });

  it("treats a stream that ends well before its duration as a retryable failure", async () => {
    const { player, outcome } = fixture(source(20));
    player.play(track("t", 60), 1000);
    const failure = await outcome as PlaybackFailure;
    assert.match(failure.message, /ended early/);
    assert.equal(failure.retryable, true);
    assert.ok(failure.positionMs >= 1190 && failure.positionMs <= 1210, `resumes from ${failure.positionMs}`);
  });

  it("holds output while gated and resumes position afterwards", async () => {
    const { player, frames, outcome } = fixture(source(20));
    player.setOutputEnabled(false);
    player.play(track("t", null));
    await new Promise((done) => setTimeout(done, 200));
    assert.equal(frames.length, 0, "nothing is sent while the voice connection cannot carry it");
    player.setOutputEnabled(true);
    assert.deepEqual(await outcome, { finished: true });
    assert.equal(frames.length, 20);
  });

  it("kills both processes when stopped", async () => {
    const { player, children } = fixture(source(1000, { hang: true }));
    player.play(track("t"));
    await new Promise((done) => setTimeout(done, 300));
    assert.equal(children.length, 2);
    player.stop();
    await Promise.all(children.map(exited));
    assert.ok(children.every((child) => child.exitCode !== null || child.signalCode !== null));
  });
});
