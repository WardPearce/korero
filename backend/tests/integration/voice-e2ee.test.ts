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
