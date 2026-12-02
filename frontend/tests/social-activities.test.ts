import { expect, test } from "bun:test";
import type { BoardDelta, DrawingObject, WatchPlayback } from "korero-chat/source";
import { appendPoint, fitTextHeight, previewPoints, zoomAt, world } from "../src/lib/activities/drawing/geometry";
import { svgBoard } from "../src/lib/activities/drawing/render";
import { DrawingReplica } from "../src/lib/activities/drawing/replica";
import { formatPlaybackTime, PlaybackClock, PlaybackSync, type PlaybackAdapter, type PlaybackSample } from "../src/lib/activities/watch/playback";

const timeline: WatchPlayback = { status: "playing", position: 10, timestamp: 5000, rate: 1 };
function playbackFixture(patch: Partial<PlaybackSample> = {}, smoothRates = true) {
  let current: PlaybackSample | undefined = { position: 11, duration: 40, buffering: false, paused: false, ended: false, rate: 1, rates: [1, 2], ...patch };
  const commands: (number | string)[][] = [];
  const adapter: PlaybackAdapter = { smoothRates, sample: () => current, play: () => { commands.push(["play"]); },
    pause: () => { commands.push(["pause"]); }, seek: (value) => { commands.push(["seek", value]); },
    rate: (value) => { commands.push(["rate", value]); }, volume: () => {}, dispose: () => {} };
  return { adapter, commands, set: (value: PlaybackSample | undefined) => { current = value; } };
}

test("watch sync handles small drift, smooth correction, and bounded seeks", () => {
  const { adapter, commands } = playbackFixture({ position: 11.1 });
  const sync = new PlaybackSync();
  expect(sync.reconcile(adapter, timeline, 6000, 0)).toBe("synced");
  expect(commands).toEqual([]);
  sync.reconcile(adapter, timeline, 6500, 500);
  expect(commands).toEqual([["rate", 1.08]]);
  sync.reconcile(adapter, timeline, 8000, 2000);
  sync.reconcile(adapter, timeline, 8200, 2200);
  expect(commands.filter(([command]) => command === "seek")).toEqual([["seek", 13]]);
});

test("late players recover after buffering or a blocked autoplay attempt", () => {
  const { adapter, commands } = playbackFixture({ position: 0, paused: true }, false);
  const sync = new PlaybackSync();
  expect(sync.reconcile(adapter, timeline, 6000, 0, { blocked: true })).toBe("blocked");
  expect(commands.some(([command]) => command === "play")).toBe(false);
  sync.reconcile(adapter, timeline, 6200, 200, { seekNow: true, resume: true });
  expect(commands.at(-1)).toEqual(["play"]);
  const buffering = playbackFixture({ buffering: true });
  expect(sync.reconcile(buffering.adapter, timeline, 7000, 1000)).toBe("buffering");
  expect(buffering.commands).toEqual([]);
  const next = playbackFixture();
  next.set(undefined);
  expect(new PlaybackSync().reconcile(next.adapter, timeline, 9000, 0)).toBe("loading");
});

test("the clock favours low-latency offset samples and resamples after a pause", () => {
  const clock = new PlaybackClock();
  clock.observe(1200, 50, 1000);
  clock.observe(1100, 400, 2000);
  expect(clock.offset).toBe(1200);
  clock.observe(840, 20, 3000);
  expect(clock.offset).toBe(840);
  clock.observe(400, 100, 100_000);
  expect(clock.offset).toBe(400);
});

test("keyed board recovery combines frozen pages and ordered updates", async () => {
  const replica = new DrawingReplica();
  const object: DrawingObject = { id: "object", kind: "pen", authorId: "alice", layer: 1, x: 0, y: 0, w: 1, h: 1, points: [0, 0, 50],
    revision: 1, style: { color: "#ff00ff", width: 3, opacity: 1, outline: true, fill: null, textSize: 10 } };
  const delta: BoardDelta = { type: "drawing.delta", from: 2, to: 3, append: { id: object.id, points: [1, 1, 30], w: 1, h: 1 } };
  expect(replica.receive(3, [delta])).toBe(false);
  await replica.recover(async (offset, revision) => {
    if (!offset) return { revision: 2, objects: [object], next: 1 };
    expect(revision).toBe(2);
    return { revision: 2, objects: [], next: null };
  }, () => true);
  expect(replica.receive(3, [delta, delta])).toBe(true);
  expect(replica.objects.get(object.id)?.points).toEqual([0, 0, 50, 1, 1, 30]);
});

test("stroke previews are bounded and zoom preserves the world point at the gesture centre", () => {
  const points: number[] = [];
  for (let i = 0; i < 200; i++) appendPoint(points, { x: 0, y: 0 }, { x: i * 2, y: i * 2 }, 0.5, 1, 120);
  expect(points.length).toBe(360);
  const preview = previewPoints(points);
  expect(preview.length).toBe(96);
  expect(preview.slice(-3)).toEqual(points.slice(-3));
  const position = { x: 80, y: 40 };
  const view = { x: -120, y: 55, scale: 0.8 };
  expect(world(zoomAt(view, position, 2), position)).toEqual(world(view, position));
});

test("edited text grows to show the new lines and exports as escaped vector content", () => {
  const shape: DrawingObject = { id: "text", kind: "text", authorId: "alice", layer: 1, x: 0, y: 0, w: 70, h: 12,
    revision: 2, text: "<tag>\n& another line", style: { color: "#111111", width: 3, opacity: 1, outline: true, fill: null, textSize: 12 } };
  expect(fitTextHeight(shape)).toBeGreaterThan(45);
  const svg = svgBoard({ x: 0, y: 0, w: 80, h: 60 }, { background: "#ffffff", grid: true },
    [{ ...shape, h: fitTextHeight(shape) }]);
  expect(svg).toContain("&lt;tag&gt;");
  expect(svg).toContain("&amp;");
  expect(svg).not.toContain("<tag>");
});


test("the scrubber formats elapsed and total time for short and long videos", () => {
  expect(formatPlaybackTime(0)).toBe("0:00");
  expect(formatPlaybackTime(173.9)).toBe("2:53");
  expect(formatPlaybackTime(3671)).toBe("1:01:11");
  expect(formatPlaybackTime(Infinity)).toBe("0:00");
});


test("a shared seek within the ordinary drift tolerance still moves the player", () => {
  const { adapter, commands } = playbackFixture({ position: 11.2 }, false);
  new PlaybackSync().reconcile(adapter, timeline, 6000, 0, { seekNow: true });
  expect(commands).toEqual([["seek", 11]]);
});
