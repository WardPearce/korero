import { expect, test } from "bun:test";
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
  await alice.rpc("activity.start", { activityId: created.id });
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
  expect(state.activityGames.map(({ id }) => id)).toEqual(["chess", "tic-tac-toe", "backgammon"]);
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
}));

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
  const { alice, bob } = await table(server, connect);
  const playing = await startTicTacToe(alice, bob);
  await bob.rpc("activity.leave", { activityId: playing.id });
  const finished = await until(() => latest(alice, playing.id), (detail) => detail?.phase === "finished");
  expect(finished!.result).toMatchObject({ winners: [0], reason: "forfeit" });
  const state = await bob.rpc<{ channelId: string | null }>("state.get");
  expect(state.channelId).toBe(LOBBY);
  await until(() => events(bob, "activity.left"), (list) => list.length > 0);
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
