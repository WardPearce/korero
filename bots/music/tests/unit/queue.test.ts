import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { QueueFullError, TrackQueue } from "../../src/queue/queue.ts";
import type { TrackInfo } from "../../src/youtube/types.ts";

const requester = { accountId: "a", displayName: "Ana" };
const track = (id: string): TrackInfo => ({ id: id.padEnd(11, "x"), title: id, artist: null, uploader: null, durationSeconds: 60,
  thumbnail: null, url: `https://www.youtube.com/watch?v=${id.padEnd(11, "x")}`, isLive: false });
const titles = (queue: TrackQueue) => queue.upcoming.map((entry) => entry.track.title);

describe("TrackQueue", () => {
  it("adds tracks with 1-based positions and advances in order", () => {
    const queue = new TrackQueue(10);
    const added = queue.add([track("a"), track("b")], requester);
    assert.deepEqual(added.map(({ position }) => position), [1, 2]);
    assert.equal(queue.advance("finished")?.track.title, "a");
    assert.deepEqual(titles(queue), ["b"]);
    assert.equal(queue.advance("finished")?.track.title, "b");
    assert.equal(queue.advance("finished"), null);
    assert.equal(queue.isEmpty, true);
  });

  it("enforces the maximum size, adding what fits", () => {
    const queue = new TrackQueue(2);
    assert.equal(queue.add([track("a"), track("b"), track("c")], requester).length, 2);
    assert.throws(() => queue.add([track("d")], requester), QueueFullError);
    queue.advance("finished");
    assert.equal(queue.space, 1, "the current track does not count against the limit");
  });

  it("removes by position and ignores bad positions", () => {
    const queue = new TrackQueue(10);
    queue.add([track("a"), track("b"), track("c")], requester);
    assert.equal(queue.remove(2)?.track.title, "b");
    assert.equal(queue.remove(0), null);
    assert.equal(queue.remove(5), null);
    assert.equal(queue.remove(1.5), null);
    assert.deepEqual(titles(queue), ["a", "c"]);
  });

  it("clears waiting tracks but keeps the current one", () => {
    const queue = new TrackQueue(10);
    queue.add([track("a"), track("b"), track("c")], requester);
    queue.advance("finished");
    assert.equal(queue.clear(), 2);
    assert.equal(queue.current?.track.title, "a");
    queue.reset();
    assert.equal(queue.current, null);
  });

  it("shuffles with a Fisher–Yates permutation", () => {
    const queue = new TrackQueue(10);
    queue.add(["a", "b", "c", "d"].map(track), requester);
    const values = [0.1, 0.9, 0.5];
    queue.shuffle(() => values.shift() ?? 0);
    const shuffled = titles(queue);
    assert.deepEqual([...shuffled].sort(), ["a", "b", "c", "d"]);
    assert.deepEqual(shuffled, ["d", "b", "c", "a"]);
  });

  it("repeats a finished track in track loop, but moves on when skipped or failed", () => {
    const queue = new TrackQueue(10);
    queue.add([track("a"), track("b"), track("c")], requester);
    queue.setLoop("track");
    const first = queue.advance("finished");
    assert.equal(queue.advance("finished"), first);
    assert.equal(queue.advance("skipped")?.track.title, "b");
    assert.equal(queue.advance("failed")?.track.title, "c");
  });

  it("cycles the queue in queue loop, dropping failed tracks", () => {
    const queue = new TrackQueue(10);
    queue.add([track("a"), track("b")], requester);
    queue.setLoop("queue");
    const order = [queue.advance("finished"), queue.advance("finished"), queue.advance("skipped"), queue.advance("finished")]
      .map((entry) => entry?.track.title);
    assert.deepEqual(order, ["a", "b", "a", "b"]);
    assert.equal(queue.advance("failed")?.track.title, "a", "b failed and is not re-queued");
    assert.deepEqual(titles(queue), []);
    assert.equal(queue.advance("finished")?.track.title, "a");
  });

  it("resets recovery counts when a track repeats", () => {
    const queue = new TrackQueue(10);
    queue.add([track("a")], requester);
    queue.setLoop("track");
    const entry = queue.advance("finished")!;
    entry.recoveries = 2;
    assert.equal(queue.advance("finished")?.recoveries, 0);
  });
});
