import { expect, test } from "bun:test";
import { fixture, until, type Device } from "../server";
import { LOBBY, roleIds } from "../../src/database";

type Server = Awaited<ReturnType<typeof fixture>>;
type Socket = Awaited<ReturnType<Server["ws"]>>;
type Channel = { id: string; neededTalkPower: number; canGrantTalk: boolean };
type Member = { connectionId: string; canTalk: boolean; talkGranted: { expiresAt: number | null } | null;
  talkRequest: { message: string; requestedAt: number } | null };
type State = { connectionId: string; channelId: string | null; channels: Channel[]; members: Member[]; canShareScreen: boolean };
type RoleDefinition = { id: string; talkPower: number; permissions: string[] };
type Listing = { builtInRoles: RoleDefinition[]; customRoles: RoleDefinition[] };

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
const listing = async (server: Server, owner: Device) =>
  (await server.call<Listing>("/api/v1/admin/accounts", undefined, owner.accessToken)).payload;

test("roles and channels carry talk power", () => withServer(async (server, owner, ownerWs) => {
  expect((await channelOf(ownerWs, LOBBY)).neededTalkPower).toBe(0);
  const { channelId } = await ownerWs.rpc<{ channelId: string }>("channel.create", { name: "Stage", neededTalkPower: 40 });
  expect((await channelOf(ownerWs, channelId)).neededTalkPower).toBe(40);
  await ownerWs.rpc("channel.edit", { channelId, neededTalkPower: 15 });
  expect((await channelOf(ownerWs, channelId)).neededTalkPower).toBe(15);
  await expect(ownerWs.rpc("channel.edit", { channelId, neededTalkPower: 1001 })).rejects.toThrow("INVALID_REQUEST");

  const builtIn = (await listing(server, owner)).builtInRoles;
  const defaults = Object.fromEntries(builtIn.map(({ id, talkPower }) => [id, talkPower]));
  expect(defaults).toMatchObject({ [roleIds.Guest]: 0, [roleIds.Member]: 0, [roleIds.Moderator]: 50,
    [roleIds.Administrator]: 75, [roleIds.Owner]: 100 });

  const edit = await server.fail("/api/v1/admin/roles/definition", { id: roleIds.Moderator, talkPower: 60 }, owner.accessToken, "PATCH");
  expect(edit.status).toBe(200);
  const tooHigh = await server.fail("/api/v1/admin/roles/definition", { id: roleIds.Moderator, talkPower: 1001 }, owner.accessToken, "PATCH");
  expect(tooHigh.status).toBe(400);
  expect((await server.fail("/api/v1/admin/roles", { name: "Plain", permissions: [] }, owner.accessToken)).status).toBe(200);
  expect((await server.fail("/api/v1/admin/roles", { name: "Loud", permissions: [], talkPower: 30 }, owner.accessToken)).status).toBe(200);
  const after = await listing(server, owner);
  expect(after.builtInRoles.find(({ id }) => id === roleIds.Moderator)!.talkPower).toBe(60);
  expect(after.customRoles.map(({ talkPower }) => talkPower).sort()).toEqual([0, 30]);
}));

test("moderators can grant talk power by default", () => withServer(async (server, owner, ownerWs) => {
  const moderator = await server.register("Moderator");
  await ownerWs.rpc("role.add", { accountId: moderator.account.id, role: roleIds.Moderator });
  const definition = (await listing(server, owner)).builtInRoles.find(({ id }) => id === roleIds.Moderator)!;
  expect(definition.permissions).toContain("grantTalkPower");
  const moderatorWs = await server.ws(moderator);
  expect((await channelOf(moderatorWs, LOBBY)).canGrantTalk).toBe(true);
  const member = await server.ws(await server.register("Member"));
  expect((await channelOf(member, LOBBY)).canGrantTalk).toBe(false);
  for (const socket of [moderatorWs, member]) socket.close();
}));

const ownMember = async (socket: Socket) => {
  const state = await socket.rpc<State>("state.get");
  return state.members.find(({ connectionId }) => connectionId === state.connectionId)!;
};
const codec = { mimeType: "audio/opus", clockRate: 48000, channels: 2, payloadType: 111 };
let nextSsrc = 5000;
/** Creates an audio producer on a fresh send transport, rejecting when the connection may not speak. */
async function produce(socket: Socket) {
  const transport = await socket.rpc<{ id: string }>("media.transport.create", { direction: "send" });
  return socket.rpc<{ id: string }>("media.producer.create", {
    kind: "audio", transportId: transport.id, rtpParameters: { codecs: [codec], encodings: [{ ssrc: nextSsrc++ }] } });
}
const stage = async (ownerWs: Socket, neededTalkPower: number) =>
  (await ownerWs.rpc<{ channelId: string }>("channel.create", { name: `Stage ${neededTalkPower}`, neededTalkPower })).channelId;

test("members below the channel's talk power cannot send", () => withServer(async (server, _owner, ownerWs) => {
  const channelId = await stage(ownerWs, 10);
  const member = await server.ws(await server.register("Member"));
  await member.rpc("channel.join", { channelId });
  expect(await ownMember(member)).toMatchObject({ canTalk: false, talkGranted: null, talkRequest: null });
  expect((await member.rpc<State>("state.get")).canShareScreen).toBe(false);
  await expect(produce(member)).rejects.toThrow("FORBIDDEN");
  member.close();
}));

test("raising the bar stops a speaker", () => withServer(async (server, _owner, ownerWs) => {
  const channelId = await stage(ownerWs, 0);
  const member = await server.ws(await server.register("Member"));
  const { connectionId } = await member.rpc<State>("channel.join", { channelId });
  expect(await ownMember(member)).toMatchObject({ canTalk: true });
  expect(await produce(member)).toHaveProperty("id");
  await ownerWs.rpc("channel.edit", { channelId, neededTalkPower: 10 });
  await until(() => member.received, (events) => events.some(({ type, payload }) =>
    type === "channel.userChanged" && payload.connectionId === connectionId && payload.canTalk === false));
  await expect(produce(member)).rejects.toThrow("FORBIDDEN");
  member.close();
}));

test("talk power is the highest held role", () => withServer(async (server, owner, ownerWs) => {
  expect((await server.fail("/api/v1/admin/roles", { name: "Speaker", permissions: [], talkPower: 20 }, owner.accessToken)).status).toBe(200);
  const account = await server.register("Member");
  const speakerId = (await listing(server, owner)).customRoles.find(({ talkPower }) => talkPower === 20)!.id;
  await ownerWs.rpc("role.add", { accountId: account.account.id, role: speakerId });
  const channelId = await stage(ownerWs, 20);
  const member = await server.ws(account);
  await member.rpc("channel.join", { channelId });
  expect(await ownMember(member)).toMatchObject({ canTalk: true });
  await ownerWs.rpc("channel.edit", { channelId, neededTalkPower: 21 });
  await until(() => ownMember(member), ({ canTalk }) => !canTalk);
  member.close();
}));

test("only the owner bypasses talk power", () => withServer(async (server, _owner, ownerWs) => {
  const channelId = await stage(ownerWs, 100);
  const adminAccount = await server.register("Admin");
  await ownerWs.rpc("role.add", { accountId: adminAccount.account.id, role: roleIds.Administrator });
  const admin = await server.ws(adminAccount);
  await admin.rpc("channel.join", { channelId });
  await ownerWs.rpc("channel.join", { channelId });
  expect(await ownMember(admin)).toMatchObject({ canTalk: false });
  expect(await ownMember(ownerWs)).toMatchObject({ canTalk: true });
  admin.close();
}));
