import { expect, test } from "bun:test";
import { createContext } from "../../../src/activities/context";
import { drawingAction, drawingSettings, createBoard, editBoard, readBoard } from "../../../src/activities/social/drawing";
import { mediaSource } from "../../../src/activities/social/media";
import { watchParty } from "../../../src/activities/social/watch";
import { responseByteBudget } from "../../../src/realtime/constants";

test("media source validation canonicalizes YouTube URLs and accepts public direct HTTPS media", () => {
  const id = "M7lc1UVf-VE";
  for (const url of [`https://youtu.be/${id}?si=discard`, `https://m.youtube.com/watch?v=${id}`, `https://youtube.com/shorts/${id}`]) {
    expect(mediaSource(url, 512)).toEqual({ provider: "youtube", videoId: id });
  }
  expect(mediaSource("https://media.korero.chat/video.mp4#t=10", 512)).toEqual({ provider: "video", url: "https://media.korero.chat/video.mp4" });
  for (const url of ["javascript:alert(1)", "http://media.korero.chat/a.mp4", "https://user:pass@media.korero.chat/a.mp4",
    "https://youtube.com/playlist?list=foo", "https://127.1/a.mp4", "https://[::1]/a.mp4", "https://media.local/a.mp4",
    "https://media.korero.chat/a.mp4?token=secret", "https://media.korero.chat/a\\b.mp4", "https://youtu.be/short"]) {
    expect(() => mediaSource(url, 512)).toThrow();
  }
  expect(() => mediaSource("https://media.korero.chat/a.mp4", 12)).toThrow();
});

test("playback anchors preserve position on rate changes and advance after a verified end", () => {
  const rules = watchParty({ social_participants: 4, watch_queue: 2, watch_url_bytes: 512 });
  const player = { seat: 0, accountId: "alice", displayName: "Alice" };
  const access = { organiserId: "alice", controllerId: "alice", administer: true };
  let state = rules.create(rules.validateSettings({}), [player], createContext(1000));
  function act(action: unknown, now: number) {
    state = rules.onAction(state, rules.validateAction(action), player, createContext(now), access);
  }
  act({ type: "add", url: "https://youtu.be/M7lc1UVf-VE" }, 1000);
  act({ type: "add", url: "https://media.korero.chat/next.mp4" }, 1000);
  expect(() => act({ type: "add", url: "https://media.korero.chat/third.mp4" }, 1000)).toThrow();
  act({ type: "play", generation: 1 }, 2000);
  act({ type: "rate", generation: 1, rate: 2 }, 4000);
  expect(state).toMatchObject({ timestamp: 4000, position: 2, rate: 2 });
  act({ type: "ended", generation: 1, duration: 60 }, 4100);
  expect(state.current).toBe(1);
  act({ type: "ended", generation: 1, duration: 60 }, 33000);
  expect(state).toMatchObject({ current: 2, generation: 2, position: 0, rate: 1, status: "playing" });
});

test("Watch Party enables SponsorBlock by default and only the active controller can skip a current segment", () => {
  const rules = watchParty({ social_participants: 4, watch_queue: 2, watch_url_bytes: 512 });
  const alice = { seat: 0, accountId: "alice", displayName: "Alice" };
  const bob = { seat: 1, accountId: "bob", displayName: "Bob" };
  const access = { organiserId: "alice", controllerId: "alice", administer: true };
  let state = rules.create(rules.validateSettings({ controls: "everyone" }), [alice, bob], createContext(1000));
  function act(action: unknown, now: number, player = alice) {
    state = rules.onAction(state, rules.validateAction(action), player, createContext(now),
      { ...access, administer: player === alice });
  }
  const skip = { type: "skipSponsor", generation: 1, seekRevision: 0, start: 3, end: 20 };
  expect(state.skipSponsors).toBe(true);
  act({ type: "add", url: "https://youtu.be/M7lc1UVf-VE" }, 1000);
  act({ type: "play", generation: 1 }, 1000);
  expect(() => act(skip, 4000, bob)).toThrow("Operation not permitted");
  act(skip, 1500);
  expect(state.seekRevision).toBe(0);
  act(skip, 4000);
  expect(state).toMatchObject({ position: 20, status: "playing", seekRevision: 1 });
  act({ type: "seek", generation: 1, position: 3 }, 4100);
  act(skip, 4200);
  expect(state).toMatchObject({ position: 3, seekRevision: 2 });
  act({ type: "sponsorBlock", enabled: false }, 4300);
  act({ ...skip, seekRevision: 2 }, 4400);
  expect(state).toMatchObject({ position: 3, seekRevision: 2, skipSponsors: false });
});

test("whiteboard snapshots page past a single realtime response; pages remain stable as edits arrive", () => {
  const limits = { board_objects: 4, board_points: 8192, board_bytes: 2_000_000, board_history: 8, board_action_bytes: 8192 };
  let board = createBoard(drawingSettings({}));
  const style = { color: "#112233", width: 4, opacity: 1, fill: null, textSize: 22, outline: true };
  const points = Array.from({ length: 512 }, () => [-999999, -888888, 100]).flat();
  const act = (action: unknown) => { board = editBoard(board, drawingAction(action), "alice", true, createContext(0), limits); };
  for (let i = 0; i < 3; i++) {
    const id = `large-stroke-${i}`;
    act({ type: "create", shape: { id, points, kind: "pen", x: 0, y: 0, w: 999999, h: 888888, style } });
    for (let j = 1; j < 16; j++) act({ type: "append", id, revision: board.document.revision, points, w: 999999, h: 888888 });
  }
  const first = readBoard(board, undefined, 0);
  expect(first.next).not.toBeNull();
  const beforeEdit = board.document.revision;
  const id = "post-snapshot-stroke";
  act({ type: "create", shape: { id, points, kind: "pen", x: 0, y: 0, w: 1, h: 1, style } });
  expect(board.document.revision).toBe(beforeEdit + 1);
  let totalBytes = 0;
  let page = first;
  const ids: string[] = [];
  for (;;) {
    const bytes = Buffer.byteLength(JSON.stringify(page));
    expect(bytes).toBeLessThan(responseByteBudget);
    totalBytes += bytes;
    ids.push(...page.objects.map(({ id }) => id));
    if (page.next === null) break;
    page = readBoard(board, first.revision, page.next);
  }
  expect(totalBytes).toBeGreaterThan(responseByteBudget);
  expect(ids).toEqual(["large-stroke-0", "large-stroke-1", "large-stroke-2"]);
  expect(() => act({ type: "create", shape: { id: "rejected-stroke", points, kind: "pen", x: 0, y: 0, w: 1, h: 1, style } })).toThrow();
});
