import { expect, test } from "bun:test";
import { KoreroClient, generateIdentity, newerActivity, type ActivityDetail, type ServerSocket, type Snapshot, type Transport } from "../src/index.js";

const account = { id: "account", displayName: "Player", role: "Member" };
const summary = { id: "activity", channelId: "lobby", gameId: "chess", phase: "lobby" as const, organiserId: "account",
  players: [{ accountId: "account", displayName: "Player", away: false }], maxPlayers: 2, spectatorCount: 0, createdAt: 1 };

function detail(revision: number, patch: Partial<ActivityDetail> = {}): ActivityDetail {
  return { id: "activity", channelId: "lobby", gameId: "chess", gameVersion: 1, phase: "playing", revision, stateRevision: revision,
    organiserId: "account", settings: {}, players: [], spectators: [], spectatorCount: 0, you: { seat: 0, spectator: false, controlling: true },
    view: { revision }, result: null, events: [], serverTime: 0, createdAt: 0, startedAt: 0, games: 0, startBlocker: null,
    permissions: { configure: false, start: false, rematch: false, join: false, spectate: false, end: true }, ...patch };
}

async function connected() {
  const snapshot: Snapshot = { account, connectionId: "connection", channelId: "lobby", channels: [], members: [], presence: [],
    serverPermissions: [], roles: [], activities: [] };
  const requests: { type: string; payload: Record<string, unknown> }[] = [];
  const replies: Record<string, unknown> = { "connection.authenticate": snapshot, "direct.pending": [], "message.history": [],
    "activity.create": detail(2, { phase: "lobby" }), "activity.action": { revision: 3 } };
  const socket: ServerSocket = {
    readyState: 1, onopen: null, onmessage: null, onerror: null, onclose: null,
    close() { socket.onclose?.(); },
    send(data) {
      const { id, type, payload } = JSON.parse(String(data));
      requests.push({ type, payload });
      queueMicrotask(() => receive({ type: "response", id, success: true, payload: replies[type] ?? {} }));
    },
  };
  const receive = (frame: object) => socket.onmessage?.({ data: JSON.stringify({ version: 1, ...frame }) });
  const transport: Transport = {
    async fetch(input, init) {
      const request = new Request(input, init);
      const { pathname } = new URL(request.url);
      if (pathname === "/api/v1/server/info") return Response.json({ serverId: "server" });
      if (pathname === "/api/v1/auth/identity/challenge") {
        return Response.json({ ...await request.json(), id: "challenge", serverId: "server", binding: "", expiresAt: Date.now() + 60000 });
      }
      if (pathname === "/api/v1/auth/identity/login") return Response.json({ account, accessToken: "a", refreshToken: "r", accessExpiresAt: Date.now() + 60000 });
      if (pathname === "/api/v1/auth/connection-ticket") return Response.json({ ticket: "ticket" });
      return Response.json({});
    },
    openSocket() {
      queueMicrotask(() => socket.onopen?.());
      return socket;
    },
  };
  const client = new KoreroClient("https://korero.example", { transport });
  await client.connect({ identity: await generateIdentity(), deviceName: "Test" });
  return { client, receive, requests };
}

test("newer activity snapshots replace older ones, never the reverse", () => {
  expect(newerActivity(detail(5), detail(4)).revision).toBe(5);
  expect(newerActivity(detail(5), detail(6)).revision).toBe(6);
  expect(newerActivity(detail(5), { ...detail(1), id: "other" }).id).toBe("other");
  expect(newerActivity(null, detail(1)).revision).toBe(1);
});

test("the client tracks activity summaries and its own activity state", async () => {
  const { client, receive, requests } = await connected();
  try {
    receive({ type: "activity.created", payload: summary });
    expect(client.state.snapshot?.activities).toEqual([summary]);

    const handle = await client.activities.create({ gameId: "chess", channelId: "lobby" });
    expect(handle.detail?.revision).toBe(2);
    const seen: number[] = [];
    const stop = handle.onState((state) => seen.push(state.revision));
    receive({ type: "activity.state", payload: detail(4) });
    // A late, older snapshot is ignored.
    receive({ type: "activity.state", payload: detail(3) });
    expect(client.state.activity?.revision).toBe(4);
    expect(seen).toEqual([4]);

    await handle.sendAction({ type: "move", from: "e2", to: "e4" });
    const sent = requests.find(({ type }) => type === "activity.action")!.payload;
    expect(sent).toMatchObject({ activityId: "activity", revision: 4, action: { type: "move", from: "e2", to: "e4" } });
    expect(String(sent.actionId)).toMatch(/^[a-f0-9]{24}$/);
    stop();

    receive({ type: "activity.updated", payload: { ...summary, phase: "playing" } });
    expect(client.state.snapshot?.activities?.[0]?.phase).toBe("playing");
    receive({ type: "activity.closed", payload: { activityId: "activity", channelId: "lobby", reason: "ended" } });
    expect(client.state.snapshot?.activities).toEqual([]);
    expect(client.state.activity).toBeNull();
    expect(handle.detail).toBeNull();
    await expect(handle.sendAction({})).rejects.toThrow("no longer open");
  } finally { await client.disconnect(); }
});

test("leaving clears the activity, and requests from a stale connection are refused", async () => {
  const { client, receive } = await connected();
  try {
    receive({ type: "activity.state", payload: detail(2) });
    expect(client.state.activity?.id).toBe("activity");
    receive({ type: "activity.left", payload: { activityId: "activity" } });
    expect(client.state.activity).toBeNull();
    await expect(client.activityRequest("old-connection", "activity.leave", { activityId: "activity" })).rejects.toThrow("connection changed");
    await expect(client.activityRequest("connection", "activity.teleport" as "activity.leave", {})).rejects.toThrow("Unsupported");
  } finally { await client.disconnect(); }
});
