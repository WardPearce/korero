import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { FramePump, type Clock } from "../../src/voice/audio-source.ts";
import { applyGain, frameBytes, frameSamples, PcmBuffer, toneFrames, volumeGain } from "../../src/voice/pcm.ts";
import type { AudioData } from "../../src/voice/wrtc.ts";

class ManualClock implements Clock {
  time = 0;
  private timers = new Map<number, { at: number; callback: () => void }>();
  private next = 1;
  now() { return this.time; }
  setTimeout(callback: () => void, ms: number) { const id = this.next++; this.timers.set(id, { at: this.time + ms, callback }); return id; }
  clearTimeout(handle: unknown) { this.timers.delete(handle as number); }
  /** Advances time, firing timers in order. */
  advance(ms: number) {
    const end = this.time + ms;
    for (;;) {
      const due = [...this.timers.entries()].filter(([, timer]) => timer.at <= end).sort((a, b) => a[1].at - b[1].at)[0];
      if (!due) break;
      this.timers.delete(due[0]);
      this.time = Math.max(this.time, due[1].at);
      due[1].callback();
    }
    this.time = end;
  }
}

const pcm = (samples: number[]) => Buffer.from(Int16Array.from(samples).buffer);
const constant = (value: number, frames: number) => pcm(new Array(frames * frameSamples).fill(value));

function pumpFixture(options: { bufferMs?: number; volume?: number } = {}) {
  const clock = new ManualClock();
  const frames: AudioData[] = [];
  const pump = new FramePump({ onData: (data) => frames.push(data) }, { clock, tickMs: 20, ...options });
  return { clock, frames, pump };
}

describe("PCM framing", () => {
  it("uses 10 ms frames of 480 mono samples at 48 kHz", () => {
    assert.equal(frameSamples, 480);
    assert.equal(frameBytes, 960);
  });

  it("assembles frames across chunk boundaries and keeps partial frames", () => {
    const buffer = new PcmBuffer();
    const samples = Array.from({ length: frameSamples + 100 }, (_, index) => index);
    const bytes = pcm(samples);
    buffer.push(bytes.subarray(0, 333));
    assert.equal(buffer.read(), null);
    buffer.push(bytes.subarray(333));
    const frame = buffer.read()!;
    assert.equal(frame.length, frameSamples);
    assert.equal(frame[0], 0);
    assert.equal(frame[479], 479);
    assert.equal(buffer.read(), null, "100 samples remain, less than a frame");
    const padded = buffer.read(true)!;
    assert.equal(padded[0], 480);
    assert.equal(padded[99], 579);
    assert.equal(padded[100], 0, "zero padded");
    assert.equal(buffer.length, 0);
  });

  it("generates a tone frame by frame", () => {
    const next = toneFrames(1000, 0.5);
    const frame = next();
    assert.equal(frame.length, frameSamples);
    assert.ok(Math.max(...frame) > 16000 && Math.max(...frame) <= 16384);
  });
});

describe("volume", () => {
  it("maps 0–100 to a clamped squared gain", () => {
    assert.equal(volumeGain(0), 0);
    assert.equal(volumeGain(100), 1);
    assert.equal(volumeGain(50), 0.25);
    assert.equal(volumeGain(150), 1);
    assert.equal(volumeGain(-5), 0);
  });

  it("scales and clamps samples", () => {
    assert.deepEqual([...applyGain(Int16Array.from([1000, -1000, 32767]), 0.5)], [500, -500, 16384]);
    assert.deepEqual([...applyGain(Int16Array.from([30000, -30000]), 2)], [32767, -32768]);
  });
});

describe("FramePump", () => {
  it("emits frames at real time, not as fast as possible", () => {
    const { clock, frames, pump } = pumpFixture();
    pump.write(constant(100, 100));
    pump.start();
    assert.equal(frames.length, 0, "the first frame goes out on the first tick");
    clock.advance(0);
    assert.equal(frames.length, 1);
    clock.advance(1000);
    assert.ok(frames.length >= 100 && frames.length <= 101, `sent ${frames.length} frames in 1s`);
    assert.ok(frames.every((frame) => frame.samples.length === 480 && frame.sampleRate === 48000 && frame.channelCount === 1));
  });

  it("applies volume to frames as they leave, mid-stream", () => {
    const { clock, frames, pump } = pumpFixture({ volume: 100 });
    pump.write(constant(1000, 50));
    pump.start();
    clock.advance(100);
    pump.setVolume(50);
    clock.advance(100);
    assert.equal(frames[0]!.samples[0], 1000);
    assert.equal(frames.at(-1)!.samples[0], 250);
  });

  it("bounds its buffer and signals drain once half empty", () => {
    const { clock, pump } = pumpFixture({ bufferMs: 100 });
    assert.equal(pump.write(constant(1, 5)), true);
    assert.equal(pump.write(constant(1, 5)), false, "10 frames = 100 ms fills the buffer");
    let drained = 0;
    pump.on("drain", () => drained++);
    pump.start();
    clock.advance(30);
    assert.equal(drained, 0);
    clock.advance(40);
    assert.equal(drained, 1);
    assert.ok(pump.bufferedMs <= 50);
  });

  it("sends silence during underflow without advancing the position", () => {
    const { clock, frames, pump } = pumpFixture();
    let underflows = 0;
    pump.on("underflow", () => underflows++);
    pump.write(constant(500, 2));
    pump.start();
    clock.advance(100);
    assert.equal(pump.positionMs, 20);
    assert.ok(frames.length >= 10);
    assert.ok(frames.slice(2).every((frame) => frame.samples.every((sample) => sample === 0)));
    assert.equal(underflows, 1, "reported once per underflow");
    pump.write(constant(500, 1));
    clock.advance(30);
    assert.equal(pump.positionMs, 30);
  });

  it("drains a partial final frame then ends", () => {
    const { clock, frames, pump } = pumpFixture();
    let ended = 0;
    pump.on("ended", () => ended++);
    pump.write(constant(7, 1));
    pump.write(pcm([7, 7, 7]));
    pump.end();
    pump.start();
    clock.advance(100);
    assert.equal(ended, 1);
    assert.equal(frames.length, 2);
    assert.equal(frames[1]!.samples[2], 7);
    assert.equal(frames[1]!.samples[3], 0);
    assert.equal(pump.isRunning, false);
    assert.equal(pump.write(constant(1, 1)), false, "no writes after end");
  });

  it("pauses and resumes without bursting", () => {
    const { clock, frames, pump } = pumpFixture();
    pump.write(constant(1, 200));
    pump.start();
    clock.advance(100);
    pump.pause();
    const paused = frames.length;
    clock.advance(5000);
    assert.equal(frames.length, paused);
    pump.start();
    clock.advance(100);
    assert.ok(frames.length - paused <= 12, `resumed with ${frames.length - paused} frames`);
  });

  it("restarts its timeline after a long stall instead of flooding", () => {
    const { clock, frames, pump } = pumpFixture();
    pump.write(constant(1, 500));
    pump.start();
    const before = frames.length;
    clock.time += 3000;
    pump.tick();
    assert.ok(frames.length - before <= 2, `sent ${frames.length - before} frames after a 3s stall`);
  });

  it("stops for good, dropping buffered audio and listeners", () => {
    const { clock, frames, pump } = pumpFixture();
    pump.write(constant(1, 50));
    pump.start();
    pump.stop();
    const count = frames.length;
    clock.advance(1000);
    assert.equal(frames.length, count);
    assert.equal(pump.bufferedMs, 0);
    assert.equal(pump.listenerCount("drain"), 0);
    assert.equal(pump.write(constant(1, 1)), false);
  });
});
