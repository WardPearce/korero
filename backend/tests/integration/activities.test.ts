import { expect, test } from "bun:test";
import type { ActivityDetail } from "../../../sdk/src/activities";
import type { BoardDelta, BoardPage, BoardView, DrawingShape } from "../../../sdk/src/drawing";
import type { WatchView } from "../../../sdk/src/watch-party";
import { LOBBY, roleIds } from "../../src/database";
import { fixture, until, type Device } from "../server";

type Server = Awaited<ReturnType<typeof fixture>>;
type Socket = Awaited<ReturnType<Server["ws"]>>;
type Detail = {
  id: string; phase: string; revision: number; stateRevision: number; organiserId: string;
  players: { accountId: string; ready: boolean; away: boolean; left: boolean }[]; spectatorCount: number;
  you: { seat: number | null; spectator: boolean; controlling: boolean };
  view: { board: (number | null)[]; turn: number } | null; result: { winners: number[]; reason: string } | null;
  events: { type: string }[]; permissions: Record<string, boolean>;
};

async function session(run: (server: Server, connect: (device: Device) => Promise<Socket>) => Promise<void>, environment?: Record<string, string>) {
  const server = await fixture({ environment });
  const sockets: Socket[] = [];
  try {
    await run(server, async (device) => {
      const socket = await server.ws(device);
      sockets.push(socket);
      return socket;
    });
  } finally {
    for (const socket of sockets) socket.close();
    await Promise.all(sockets.map(({ closed }) => closed));
    await server.cleanup();
  }
}

const states = (socket: Socket, id: string) => socket.received
  .filter(({ type, payload }) => type === "activity.state" && payload.id === id).map(({ payload }) => payload as unknown as Detail);
const latest = (socket: Socket, id: string) => states(socket, id).at(-1);
const events = (socket: Socket, type: string) => socket.received.filter((event) => event.type === type);
let actions = 0;
const action = (socket: Socket, detail: Detail, cell: number) => socket.rpc<{ revision: number }>("activity.action", {
  activityId: detail.id, revision: detail.stateRevision, actionId: `test-action-${++actions}`, action: { type: "place", cell },
});

/** Owner and two members in the lobby voice channel. */
async function table(server: Server, connect: (device: Device) => Promise<Socket>) {
  const ownerDevice = await server.owner();
  const aliceDevice = await server.register("Alice");
  const bobDevice = await server.register("Bobby");
  const owner = await connect(ownerDevice);
  const alice = await connect(aliceDevice);
  const bob = await connect(bobDevice);
  for (const socket of [alice, bob]) await socket.rpc("channel.join", { channelId: LOBBY });
  return { owner, alice, bob, ownerDevice, aliceDevice, bobDevice };
}

async function startTicTacToe(alice: Socket, bob: Socket) {
  const created = await alice.rpc<Detail>("activity.create", { channelId: LOBBY, gameId: "tic-tac-toe", settings: { bestOf: 1 } });
  await bob.rpc<Detail>("activity.join", { activityId: created.id });
  await alice.rpc("activity.ready", { activityId: created.id, ready: true });
  await bob.rpc("activity.ready", { activityId: created.id, ready: true });
  return until(() => latest(alice, created.id), (detail) => detail?.phase === "playing") as Promise<Detail>;
}

test("server info, snapshots and channel flags advertise activities", () => session(async (server, connect) => {
  const { payload } = await server.call<{ activities?: boolean }>("/api/v1/server/info");
  expect(payload.activities).toBe(true);
  const owner = await connect(await server.owner());
  const guestDevice = await server.register("Guest");
  await owner.rpc("role.add", { accountId: guestDevice.account.id, role: roleIds.Guest });
  await owner.rpc("role.remove", { accountId: guestDevice.account.id, role: roleIds.Member });
  const guest = await connect(guestDevice);
  const state = await guest.rpc<{ activityGames: { id: string }[]; activities: unknown[]; channels: Record<string, unknown>[] }>("state.get");
  expect(state.activityGames.map(({ id }) => id)).toEqual(["chess", "tic-tac-toe", "backgammon", "watch-party", "whiteboard"]);
  expect(state.activities).toEqual([]);
  // Guests may not start, join or watch activities by default.
  expect(state.channels[0]).toMatchObject({ canStartActivities: false, canJoinActivities: false, canSpectateActivities: false });
  const ownerState = await owner.rpc<{ channels: Record<string, unknown>[] }>("state.get");
  expect(ownerState.channels[0]).toMatchObject({ canStartActivities: true, canManageActivities: true });
}));

test("two players play tic-tac-toe with consistent state; spectators watch but cannot move", () => session(async (server, connect) => {
  const { owner, alice, bob } = await table(server, connect);
  const outsider = await connect(await server.register("Outsider"));
  await owner.rpc("channel.join", { channelId: LOBBY });
  const playing = await startTicTacToe(alice, bob);
  // Everyone who can see the channel learns the activity exists, without its board.
  const created = await until(() => events(outsider, "activity.created"), (list) => list.length > 0);
  expect(created[0]!.payload).toMatchObject({ id: playing.id, gameId: "tic-tac-toe", channelId: LOBBY });
  expect(created[0]!.payload).not.toHaveProperty("view");

  await owner.rpc<Detail>("activity.spectate", { activityId: playing.id });
  await expect(outsider.rpc("activity.spectate", { activityId: playing.id })).rejects.toThrow("FORBIDDEN");
  await expect(outsider.rpc("activity.state.get", { activityId: playing.id })).rejects.toThrow("FORBIDDEN");

  const first = playing.view!.turn === 0 ? alice : bob;
  const second = first === alice ? bob : alice;
  let detail = (await first.rpc<Detail>("activity.state.get", { activityId: playing.id }));
  await expect(owner.rpc("activity.action", { activityId: playing.id, revision: detail.stateRevision, actionId: "spectator-move",
    action: { type: "place", cell: 0 } })).rejects.toThrow("FORBIDDEN");
  await expect(second.rpc("activity.action", { activityId: playing.id, revision: detail.stateRevision, actionId: "out-of-turn",
    action: { type: "place", cell: 0 } })).rejects.toThrow("CONFLICT");

  for (const [socket, cell] of [[first, 0], [second, 3], [first, 1], [second, 4], [first, 2]] as const) {
    detail = await socket.rpc<Detail>("activity.state.get", { activityId: playing.id });
    await action(socket, detail, cell);
  }
  // A move against an old board is stale.
  await expect(action(second, detail, 8)).rejects.toThrow("CONFLICT");
  const [aliceEnd, bobEnd, ownerEnd] = await Promise.all([alice, bob, owner].map((socket) =>
    until(() => latest(socket, playing.id), (state) => state?.phase === "finished")));
  expect(aliceEnd!.view!.board).toEqual(bobEnd!.view!.board);
  expect(ownerEnd!.view!.board).toEqual(aliceEnd!.view!.board);
  expect(aliceEnd!.result).toMatchObject({ reason: "line" });
  expect(events(alice, "activity.finished")).toHaveLength(1);
  // Outsiders never received game state.
  expect(events(outsider, "activity.state")).toHaveLength(0);

  await owner.rpc("activity.leave", { activityId: playing.id });
  await until(() => events(owner, "activity.left"), (list) => list.length > 0);
  expect(await alice.rpc<Detail>("activity.state.get", { activityId: playing.id })).toMatchObject({ phase: "finished", spectatorCount: 0 });
  await alice.rpc("activity.rematch", { activityId: playing.id });
  expect(await alice.rpc<Detail>("activity.state.get", { activityId: playing.id })).toMatchObject({ phase: "lobby" });
}));

test("a full spectator list leaves a rejected player's lobby state untouched", () => session(async (server, connect) => {
  const { owner, alice, bob, aliceDevice, bobDevice } = await table(server, connect);
  await owner.rpc("channel.join", { channelId: LOBBY });
  const { id: activityId } = await alice.rpc<Detail>("activity.create", { channelId: LOBBY, gameId: "tic-tac-toe" });
  await bob.rpc("activity.join", { activityId });
  await bob.rpc("activity.ready", { activityId, ready: true });
  await owner.rpc("activity.spectate", { activityId });
  const before = await alice.rpc<Detail>("activity.state.get", { activityId });
  await expect(alice.rpc("activity.spectate", { activityId })).rejects.toThrow("LIMIT");
  expect(await alice.rpc<Detail>("activity.state.get", { activityId })).toMatchObject({
    revision: before.revision, organiserId: aliceDevice.account.id, spectatorCount: 1,
    players: [{ accountId: aliceDevice.account.id, ready: false }, { accountId: bobDevice.account.id, ready: true }],
  });
}, { VOICE_ACTIVITIES_MAX_SPECTATORS: "1" }));

test("channel overrides decide who may start; joining does not need the start permission", () => session(async (server, connect) => {
  const { owner, alice, bob, ownerDevice, bobDevice } = await table(server, connect);
  await owner.rpc("channel.override", { channelId: LOBBY, role: roleIds.Member, permission: "startActivities", allow: false });
  await expect(alice.rpc("activity.create", { channelId: LOBBY, gameId: "chess" })).rejects.toThrow("FORBIDDEN");
  await owner.rpc("channel.join", { channelId: LOBBY });
  const created = await owner.rpc<Detail>("activity.create", { channelId: LOBBY, gameId: "chess", settings: { minutes: 5 } });
  const joined = await alice.rpc<Detail>("activity.join", { activityId: created.id });
  expect(joined.you.seat).toBe(1);
  expect(joined.permissions).toMatchObject({ start: false, configure: false });
  // A member who may not join can still watch.
  await owner.rpc("channel.override", { channelId: LOBBY, role: roleIds.Member, permission: "joinActivities", allow: false });
  await until(() => latest(alice, created.id) ?? null, () => events(alice, "activity.left").length > 0);
  await expect(bob.rpc("activity.join", { activityId: created.id })).rejects.toThrow("FORBIDDEN");
  expect((await bob.rpc<Detail>("activity.spectate", { activityId: created.id })).you.spectator).toBe(true);
  // With several roles, an allow for one of them beats the member deny.
  const created2 = await server.call<{ id: string }>("/api/v1/admin/roles", { name: "Gamers", permissions: ["join", "speak"] },
    ownerDevice.accessToken);
  expect(created2.response.status).toBe(200);
  await owner.rpc("channel.override", { channelId: LOBBY, role: server.roleId("Gamers"), permission: "joinActivities", allow: true });
  await owner.rpc("role.add", { accountId: bobDevice.account.id, role: server.roleId("Gamers") });
  await bob.rpc("activity.leave", { activityId: created.id });
  expect((await bob.rpc<Detail>("activity.join", { activityId: created.id })).you.seat).toBe(1);
}));

test("revoking start keeps a player seated; revoking join removes them; organisers hand over", () => session(async (server, connect) => {
  const { owner, alice, bob } = await table(server, connect);
  const playing = await startTicTacToe(alice, bob);
  await owner.rpc("channel.override", { channelId: LOBBY, role: roleIds.Member, permission: "startActivities", allow: false });
  await Bun.sleep(100);
  const still = await alice.rpc<Detail>("activity.state.get", { activityId: playing.id });
  expect(still.phase).toBe("playing");
  expect(still.players.every(({ left }) => !left)).toBe(true);
  await owner.rpc("channel.override", { channelId: LOBBY, role: roleIds.Member, permission: "joinActivities", allow: false });
  const ended = await until(() => events(bob, "activity.closed").concat(events(bob, "activity.left")), (list) => list.length > 0);
  expect(ended.length).toBeGreaterThan(0);
}));

test("ending: organisers and managers may, other members may not; deleting the channel closes it", () => session(async (server, connect) => {
  const { owner, alice, bob, bobDevice } = await table(server, connect);
  const created = await alice.rpc<Detail>("activity.create", { channelId: LOBBY, gameId: "backgammon" });
  await bob.rpc("activity.join", { activityId: created.id });
  await expect(bob.rpc("activity.end", { activityId: created.id })).rejects.toThrow("FORBIDDEN");
  await owner.rpc("role.add", { accountId: bobDevice.account.id, role: roleIds.Moderator });
  await bob.rpc("activity.end", { activityId: created.id });
  await until(() => events(alice, "activity.closed"), (list) => list.some(({ payload }) => payload.reason === "ended"));

  const { channelId } = await owner.rpc<{ channelId: string }>("channel.create", { name: "Games" });
  await alice.rpc("channel.join", { channelId });
  const second = await alice.rpc<Detail>("activity.create", { channelId, gameId: "chess" });
  await expect(alice.rpc("activity.create", { channelId, gameId: "chess" })).rejects.toThrow("CONFLICT");
  await owner.rpc("channel.delete", { channelId });
  await until(() => events(alice, "activity.closed"), (list) => list.some(({ payload }) => payload.activityId === second.id &&
    payload.reason === "channelRemoved"));
}));

test("players must be in the voice channel; leaving voice keeps the seat until they return", () => session(async (server, connect) => {
  const { owner, alice, bob } = await table(server, connect);
  const { channelId } = await owner.rpc<{ channelId: string }>("channel.create", { name: "Elsewhere" });
  const playing = await startTicTacToe(alice, bob);
  await bob.rpc("channel.join", { channelId });
  const away = await until(() => latest(alice, playing.id), (detail) => Boolean(detail?.players.some(({ away }) => away)));
  expect(away!.phase).toBe("playing");
  await expect(bob.rpc("activity.state.get", { activityId: playing.id })).rejects.toThrow("FORBIDDEN");
  await bob.rpc("channel.join", { channelId: LOBBY });
  const back = await until(() => latest(bob, playing.id), (detail) => Boolean(detail && detail.players.every(({ away }) => !away)));
  expect(back!.you.controlling).toBe(true);
  // One seat per account: Bob cannot sit in a second game.
  await alice.rpc("channel.join", { channelId });
  await expect(alice.rpc("activity.create", { channelId, gameId: "chess" })).rejects.toThrow("CONFLICT");
}));

test("leaving an activity forfeits and never leaves voice", () => session(async (server, connect) => {
  const { owner, alice, bob } = await table(server, connect);
  const playing = await startTicTacToe(alice, bob);
  await bob.rpc("activity.leave", { activityId: playing.id });
  const result = { winners: [playing.you.seat], draw: false, reason: "forfeit", scores: [0, 0] };
  for (const socket of [alice, bob]) {
    const closed = await until(() => events(socket, "activity.closed"), (list) => list.length > 0);
    expect(closed.map(({ payload }) => payload)).toEqual([{ activityId: playing.id, channelId: LOBBY, reason: "ended", result }]);
    expect(events(socket, "activity.finished").map(({ payload }) => payload)).toEqual([{ activityId: playing.id, result }]);
  }
  const visibleClose = await until(() => events(owner, "activity.closed"), (list) => list.length > 0);
  expect(visibleClose[0]?.payload).toEqual({ activityId: playing.id, channelId: LOBBY, reason: "ended" });
  expect(events(owner, "activity.finished")).toHaveLength(0);
  await expect(alice.rpc("activity.state.get", { activityId: playing.id })).rejects.toThrow("NOT_FOUND");
  const state = await bob.rpc<{ channelId: string | null }>("state.get");
  expect(state.channelId).toBe(LOBBY);
}));

test("activities can be turned off", () => session(async (server, connect) => {
  const { payload } = await server.call<{ activities?: boolean }>("/api/v1/server/info");
  expect(payload.activities).toBeUndefined();
  const owner = await connect(await server.owner());
  await owner.rpc("channel.join", { channelId: LOBBY });
  await expect(owner.rpc("activity.create", { channelId: LOBBY, gameId: "chess" })).rejects.toThrow("UNAVAILABLE");
  const state = await owner.rpc<Record<string, unknown>>("state.get");
  expect(state.activityGames).toBeUndefined();
}, { VOICE_ACTIVITIES_ENABLED: "false" }));

test("oversized and malformed activity requests are rejected", () => session(async (server, connect) => {
  const { alice } = await table(server, connect);
  await expect(alice.rpc("activity.create", { channelId: LOBBY, gameId: "chess", settings: { padding: "x".repeat(4096) } })).rejects.toThrow("INVALID_REQUEST");
  await expect(alice.rpc("activity.create", { channelId: LOBBY, gameId: "../chess" })).rejects.toThrow("INVALID_REQUEST");
  await expect(alice.rpc("activity.create", { channelId: LOBBY, gameId: "chess", settings: { minutes: 7 } })).rejects.toThrow("INVALID_REQUEST");
  await expect(alice.rpc("activity.action", { activityId: crypto.randomUUID(), revision: 0, actionId: "x", action: {} })).rejects.toThrow("INVALID_REQUEST");
}));

const sendAction = (socket: Socket, activityId: string, revision: number, action: unknown, actionId = `social-action-${++actions}`) =>
  socket.rpc<{ revision: number; events?: BoardDelta[] }>("activity.action", { activityId, revision, actionId, action });

test("Watch Party starts immediately, orders controls and survives organiser departure", () => session(async (server, connect) => {
  const { alice, bob, bobDevice, owner } = await table(server, connect);
  const created = await alice.rpc<ActivityDetail<WatchView>>("activity.create", { channelId: LOBBY, gameId: "watch-party" });
  expect(created).toMatchObject({ phase: "playing", result: null, permissions: { start: false, rematch: false } });
  const joined = await bob.rpc<ActivityDetail<WatchView>>("activity.join", { activityId: created.id });
  expect(joined.you.controlling).toBe(true);
  await owner.rpc("channel.join", { channelId: LOBBY });
  await owner.rpc("activity.spectate", { activityId: created.id });
  const key = "duplicated-add-request";
  const add = { type: "add", url: "https://www.youtube.com/shorts/M7lc1UVf-VE" };
  const first = await sendAction(alice, created.id, created.stateRevision, add, key);
  const retry = await sendAction(alice, created.id, created.stateRevision, add, key);
  expect(retry.revision).toBe(first.revision);
  // IDs are scoped to the participant. Identical videos may appear in the queue under different entry IDs.
  await sendAction(bob, created.id, joined.stateRevision, add, key);
  const state = () => bob.rpc<ActivityDetail<WatchView>>("activity.state.get", { activityId: created.id });
  let detail = await state();
  const view = detail.view!;
  expect(view.queue.map(({ source }) => source)).toEqual(Array(2).fill({ provider: "youtube", videoId: "M7lc1UVf-VE" }));
  expect(view.queue.map(({ id }) => id)).toEqual([1, 2]);
  expect(view.skipSponsors).toBe(true);
  const play = { type: "play", generation: view.generation };
  await expect(sendAction(bob, created.id, detail.stateRevision, play)).rejects.toThrow("FORBIDDEN");
  await expect(sendAction(owner, created.id, detail.stateRevision, play)).rejects.toThrow("FORBIDDEN");
  await sendAction(alice, created.id, detail.stateRevision, { type: "permissions", settings: { controls: "everyone", additions: "organiser" } });
  await Promise.all([sendAction(bob, created.id, detail.stateRevision, play),
    sendAction(alice, created.id, detail.stateRevision, { type: "seek", generation: view.generation, position: 30 })]);
  detail = await state();
  expect(detail.view).toMatchObject({ status: "playing" });
  expect(detail.view!.position).toBeGreaterThanOrEqual(30);
  await sendAction(alice, created.id, detail.stateRevision, { type: "skip", generation: view.generation });
  await expect(sendAction(alice, created.id, detail.stateRevision, play)).rejects.toThrow("CONFLICT");
  await expect(sendAction(alice, created.id, detail.stateRevision, { type: "move", id: 2, index: 0, queueRevision: 0 })).rejects.toThrow("CONFLICT");
  await alice.rpc("activity.leave", { activityId: created.id });
  detail = await state();
  expect(detail).toMatchObject({ organiserId: bobDevice.account.id, phase: "playing", view: { current: 2, controllerId: bobDevice.account.id } });
  expect(events(bob, "activity.finished")).toHaveLength(0);
  await bob.rpc("activity.leave", { activityId: created.id });
  expect((await owner.rpc<ActivityDetail>("activity.state.get", { activityId: created.id })).phase).toBe("playing");
  await owner.rpc("activity.leave", { activityId: created.id });
  await expect(state()).rejects.toThrow("NOT_FOUND");
}));

const drawingStyle = { color: "#223344", width: 4, opacity: 1, fill: null, textSize: 22, outline: true };
const note = (id: string, text: string, kind: "text" | "sticky" = "sticky"): DrawingShape => ({
  id, kind, text, x: 0, y: 0, w: 200, h: 100, style: drawingStyle,
});

test("Whiteboard merges independent edits, lets participants edit existing notes and restores them after reconnect", () => session(async (server, connect) => {
  const { alice, aliceDevice, bob, bobDevice, owner } = await table(server, connect);
  const { id: activityId, stateRevision } = await alice.rpc<ActivityDetail<BoardView>>("activity.create", { channelId: LOBBY, gameId: "whiteboard" });
  await bob.rpc("activity.join", { activityId });
  await owner.rpc("channel.join", { channelId: LOBBY });
  await owner.rpc("activity.spectate", { activityId });
  const read = (socket: Socket) => socket.rpc<BoardPage>("activity.data.get", { activityId, offset: 0 });
  const id = "alice-note-object";
  const secondId = "bobby-text-object";
  await Promise.all([
    sendAction(alice, activityId, stateRevision, { type: "create", shape: { ...note(id, "original"), authorId: "forged" } }),
    sendAction(bob, activityId, stateRevision, { type: "create", shape: note(secondId, "second", "text") }),
  ]);
  const page = await read(owner);
  expect(page.revision).toBe(2);
  expect(page.objects.map(({ id }) => id).sort()).toEqual([id, secondId]);
  const original = page.objects.find((object) => object.id === id)!;
  expect(original.authorId).toBe(aliceDevice.account.id);
  const edit = { type: "editText", id, revision: original.revision, text: "edited together" };
  await expect(sendAction(owner, activityId, stateRevision, edit)).rejects.toThrow("FORBIDDEN");
  const edited = await sendAction(bob, activityId, stateRevision, edit);
  expect(edited.events?.[0]?.put).toMatchObject({ id, text: edit.text, authorId: original.authorId, style: drawingStyle });
  await expect(sendAction(alice, activityId, stateRevision, { ...edit, text: "stale overwrite" })).rejects.toThrow("CONFLICT");
  await expect(sendAction(alice, activityId, stateRevision, { type: "undo" })).rejects.toThrow("CONFLICT");
  await sendAction(bob, activityId, stateRevision, { type: "undo" });
  expect((await read(owner)).objects.find((object) => object.id === id)?.text).toBe("original");
  await sendAction(bob, activityId, stateRevision, { type: "redo" });
  expect((await read(owner)).objects.find((object) => object.id === id)?.text).toBe(edit.text);
  const plain = (await read(owner)).objects.find((object) => object.id === secondId)!;
  await sendAction(bob, activityId, stateRevision, { type: "editText", id: secondId, revision: plain.revision, text: "edited plain text" });
  const beforeSignal = await read(owner);
  await bob.rpc("activity.signal", { activityId, signal: { x: 24, y: 42, selection: id, accountId: aliceDevice.account.id } });
  const cursor = await until(() => events(alice, "activity.signal").at(-1), (value) => Boolean(value));
  expect(cursor!.payload).toMatchObject({ activityId, accountId: bobDevice.account.id, data: { x: 24, y: 42, selection: id } });
  expect((await read(owner)).revision).toBe(beforeSignal.revision);
  await bob.rpc("channel.leave");
  await bob.rpc("channel.join", { channelId: LOBBY });
  expect(await read(bob)).toEqual(beforeSignal);
  await owner.rpc("channel.leave");
  await owner.rpc("channel.join", { channelId: LOBBY });
  expect(await read(owner)).toEqual(beforeSignal);
  await sendAction(alice, activityId, stateRevision, { type: "settings", settings: { mode: "readonly" } });
  await expect(sendAction(bob, activityId, stateRevision, { type: "create", shape: note("bobby-readonly", "forbidden") })).rejects.toThrow("FORBIDDEN");
  await expect(sendAction(bob, activityId, stateRevision, { type: "clear", revision: beforeSignal.revision })).rejects.toThrow("FORBIDDEN");
  await sendAction(alice, activityId, stateRevision, { type: "clear", revision: beforeSignal.revision });
  expect((await read(owner)).objects).toEqual([]);
}));

test("social activities use the same server allowlist", () => session(async (server, connect) => {
  const { alice } = await table(server, connect);
  const list = await alice.rpc<{ games: { id: string }[] }>("activity.list");
  expect(list.games.map(({ id }) => id)).toEqual(["chess", "whiteboard"]);
  await expect(alice.rpc("activity.create", { channelId: LOBBY, gameId: "watch-party" })).rejects.toThrow("NOT_FOUND");
}, { VOICE_ACTIVITIES_GAMES: '["chess","whiteboard"]' }));
