import { expect, test } from "bun:test";
import { fixture, type Device } from "../server";
import { LOBBY } from "../../src/database";

type Server = Awaited<ReturnType<typeof fixture>>;
type Socket = Awaited<ReturnType<Server["ws"]>>;
type Channel = { id: string; e2ee: boolean };
type State = { channels: Channel[] };

async function withServer(run: (server: Server, owner: Device, ownerWs: Socket) => Promise<void>) {
  const server = await fixture();
  try {
    const owner = await server.owner();
    const ownerWs = await server.ws(owner);
    await run(server, owner, ownerWs);
  } finally { await server.cleanup(); }
}

const channelOf = async (socket: Socket, id: string) =>
  (await socket.rpc<State>("state.get")).channels.find((channel) => channel.id === id)!;

test("channels store e2ee at creation and keep it", () => withServer(async (_server, _owner, ownerWs) => {
  expect((await channelOf(ownerWs, LOBBY)).e2ee).toBe(false);
  const plain = await ownerWs.rpc<{ channelId: string }>("channel.create", { name: "Plain" });
  expect((await channelOf(ownerWs, plain.channelId)).e2ee).toBe(false);
  const secret = await ownerWs.rpc<{ channelId: string }>("channel.create", { name: "Secret", e2ee: true });
  expect((await channelOf(ownerWs, secret.channelId)).e2ee).toBe(true);
  await ownerWs.rpc("channel.edit", { channelId: secret.channelId, name: "Renamed" });
  expect((await channelOf(ownerWs, secret.channelId)).e2ee).toBe(true);
  await expect(ownerWs.rpc("channel.edit", { channelId: secret.channelId, e2ee: false })).rejects.toThrow("INVALID_REQUEST");
}));

test("server info advertises voiceE2ee", () => withServer(async (server) => {
  const info = await server.call<{ voiceE2ee?: boolean }>("/api/v1/server/info");
  expect(info.payload.voiceE2ee).toBe(true);
}));

type Joined = { channelId: string; connectionId: string; members: { connectionId: string; publicKey?: string }[] };

test("only voiceE2ee connections may join an e2ee channel", () => withServer(async (server, _owner, ownerWs) => {
  const { channelId } = await ownerWs.rpc<{ channelId: string }>("channel.create", { name: "Secret", e2ee: true });
  const legacy = await server.ws(await server.register("Legacy"));
  await expect(legacy.rpc("channel.join", { channelId })).rejects.toThrow("E2EE_UNSUPPORTED");
  const modern = await server.ws(await server.register("Modern"), { features: ["voiceE2ee"] });
  const state = await modern.rpc<Joined>("channel.join", { channelId });
  expect(state.channelId).toBe(channelId);
  expect(state.members.find((m) => m.connectionId === state.connectionId)!.publicKey).toMatch(/^[A-Za-z0-9_-]{43}$/);
}));

test("plain channel members carry no publicKey", () => withServer(async (server) => {
  const modern = await server.ws(await server.register("Modern"), { features: ["voiceE2ee"] });
  const state = await modern.rpc<Joined>("channel.join", { channelId: LOBBY });
  expect(state.members.length).toBeGreaterThan(0);
  for (const member of state.members) expect(member.publicKey).toBeUndefined();
}));

test("a bulk move into an e2ee channel fails whole when one connection lacks support", () => withServer(async (server, owner) => {
  const ownerWs = await server.ws(owner, { features: ["voiceE2ee"] });
  const { channelId } = await ownerWs.rpc<{ channelId: string }>("channel.create", { name: "Secret", e2ee: true });
  const modern = await server.ws(await server.register("Modern"), { features: ["voiceE2ee"] });
  const legacy = await server.ws(await server.register("Legacy"));
  const modernId = (await modern.rpc<Joined>("channel.join", { channelId: LOBBY })).connectionId;
  const legacyId = (await legacy.rpc<Joined>("channel.join", { channelId: LOBBY })).connectionId;
  await expect(ownerWs.rpc("channel.move", { connectionIds: [modernId, legacyId], channelId })).rejects.toThrow("E2EE_UNSUPPORTED");
  const snapshot = await ownerWs.rpc<{ channelMembers: Record<string, { connectionId: string }[]> }>("state.get");
  expect(snapshot.channelMembers[LOBBY]!.map((m) => m.connectionId)).toEqual(expect.arrayContaining([modernId, legacyId]));
  await ownerWs.rpc("channel.move", { connectionIds: [modernId], channelId });
}));

test("a temporary e2ee channel refuses a creator without support", () => withServer(async (server, owner, ownerWs) => {
  const legacy = await server.ws(owner);
  const before = (await channelCount(ownerWs));
  await expect(legacy.rpc("channel.create", { name: "Temp", temporary: true, e2ee: true })).rejects.toThrow("E2EE_UNSUPPORTED");
  expect(await channelCount(ownerWs)).toBe(before);
}));

test("nobody may whisper into an e2ee channel", () => withServer(async (server, owner) => {
  const ownerWs = await server.ws(owner, { features: ["voiceE2ee"] });
  const { channelId } = await ownerWs.rpc<{ channelId: string }>("channel.create", { name: "Secret", e2ee: true });
  const other = await server.ws(await server.register("Other"), { features: ["voiceE2ee"] });
  await other.rpc("channel.join", { channelId });
  await ownerWs.rpc("channel.join", { channelId: LOBBY });
  await expect(ownerWs.rpc("media.transport.create", { direction: "send", whisperChannelId: channelId })).rejects.toThrow("FORBIDDEN");
}));

const channelCount = async (socket: Socket) => (await socket.rpc<State>("state.get")).channels.length;
