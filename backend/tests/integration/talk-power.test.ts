import { expect, test } from "bun:test";
import { fixture, testIdentity, until, type Device } from "../server";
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

/** An owner, a moderator and a member, with the member and moderator in a channel needing 10 talk power. */
async function room(server: Server, ownerWs: Socket, identity = testIdentity()) {
  const channelId = await stage(ownerWs, 10);
  const moderatorAccount = await server.register("Moderator");
  await ownerWs.rpc("role.add", { accountId: moderatorAccount.account.id, role: roleIds.Moderator });
  const moderator = await server.ws(moderatorAccount);
  const memberAccount = await server.register("Member", identity);
  const member = await server.ws(memberAccount);
  await moderator.rpc("channel.join", { channelId });
  const { connectionId } = await member.rpc<State>("channel.join", { channelId });
  const seen = (socket: Socket, check: (member: Member) => boolean) => until(() => socket.received, (events) => events.some(({ type, payload }) =>
    type === "channel.userChanged" && payload.connectionId === connectionId && check(payload as unknown as Member)));
  return { channelId, moderator, member, memberAccount, connectionId, seen, close: () => { moderator.close(); member.close(); } };
}

test("members can request to talk and moderators can grant it", () => withServer(async (server, _owner, ownerWs) => {
  const { moderator, member, connectionId, seen, close } = await room(server, ownerWs);
  expect(await member.rpc("talk.request", { message: "  question  " })).toEqual({});
  await seen(moderator, ({ talkRequest }) => talkRequest?.message === "question");
  await expect(member.rpc("talk.request", { message: "x".repeat(101) })).rejects.toThrow("INVALID_REQUEST");
  expect(await moderator.rpc("talk.grant", { connectionId })).toEqual({});
  expect(await ownMember(member)).toMatchObject({ canTalk: true, talkGranted: { expiresAt: null }, talkRequest: null });
  expect(await produce(member)).toHaveProperty("id");
  await expect(member.rpc("talk.request", {})).rejects.toThrow("FORBIDDEN");
  const audit = await ownerWs.rpc<unknown>("admin.audit", {});
  expect(JSON.stringify(audit)).toContain("talk.granted");
  close();
}));

test("members can cancel their request and moderators can dismiss one", () => withServer(async (server, _owner, ownerWs) => {
  const { moderator, member, connectionId, seen, close } = await room(server, ownerWs);
  await member.rpc("talk.request", {});
  expect((await ownMember(member)).talkRequest).toMatchObject({ message: "" });
  await member.rpc("talk.cancelRequest", {});
  expect((await ownMember(member)).talkRequest).toBeNull();
  await member.rpc("talk.request", {});
  await moderator.rpc("talk.dismissRequest", { connectionId });
  await seen(moderator, ({ talkRequest, canTalk }) => talkRequest === null && !canTalk);
  close();
}));

test("revoking stops the speaker", () => withServer(async (server, _owner, ownerWs) => {
  const { moderator, member, connectionId, close } = await room(server, ownerWs);
  await moderator.rpc("talk.grant", { connectionId });
  expect(await produce(member)).toHaveProperty("id");
  await moderator.rpc("talk.revoke", { connectionId });
  expect(await ownMember(member)).toMatchObject({ canTalk: false, talkGranted: null });
  await expect(produce(member)).rejects.toThrow("FORBIDDEN");
  expect(JSON.stringify(await ownerWs.rpc<unknown>("admin.audit", {}))).toContain("talk.revoked");
  close();
}));

test("grants and requests end when leaving", () => withServer(async (server, _owner, ownerWs) => {
  const { channelId, moderator, member, connectionId, close } = await room(server, ownerWs);
  await moderator.rpc("talk.grant", { connectionId });
  await member.rpc("channel.leave", {});
  await member.rpc("channel.join", { channelId });
  expect(await ownMember(member)).toMatchObject({ canTalk: false, talkGranted: null });
  await member.rpc("talk.request", {});
  await member.rpc("channel.leave", {});
  await member.rpc("channel.join", { channelId });
  expect((await ownMember(member)).talkRequest).toBeNull();
  close();
}));

test("grants are per connection", () => withServer(async (server, _owner, ownerWs) => {
  const identity = testIdentity();
  const { channelId, moderator, connectionId, close } = await room(server, ownerWs, identity);
  await moderator.rpc("talk.grant", { connectionId });
  const { payload: device } = await server.call<Device>("/api/v1/auth/identity/login", await server.proof("login", identity));
  const second = await server.ws(device);
  await second.rpc("channel.join", { channelId });
  expect(await ownMember(second)).toMatchObject({ canTalk: false });
  second.close();
  close();
}));

test("timed grants expire", () => withServer(async (server, _owner, ownerWs) => {
  const { moderator, member, connectionId, seen, close } = await room(server, ownerWs);
  await moderator.rpc("talk.grant", { connectionId, expiresInSeconds: 1 });
  expect((await ownMember(member)).talkGranted?.expiresAt).toBeGreaterThan(Date.now() - 1000);
  await seen(moderator, ({ canTalk, talkGranted }) => !canTalk && talkGranted === null);
  await expect(produce(member)).rejects.toThrow("FORBIDDEN");
  close();
}));

test("granting needs grantTalkPower and a higher rank", () => withServer(async (server, _owner, ownerWs) => {
  const { channelId, moderator, member, connectionId, close } = await room(server, ownerWs);
  const other = await server.ws(await server.register("Other"));
  await other.rpc("channel.join", { channelId });
  await expect(other.rpc("talk.grant", { connectionId })).rejects.toThrow("FORBIDDEN");
  await ownerWs.rpc("channel.join", { channelId });
  const ownerConnection = (await ownerWs.rpc<State>("state.get")).connectionId;
  await expect(moderator.rpc("talk.grant", { connectionId: ownerConnection })).rejects.toThrow("FORBIDDEN");
  await ownerWs.rpc("channel.override", { channelId, role: roleIds.Moderator, permission: "grantTalkPower", allow: false });
  await expect(moderator.rpc("talk.grant", { connectionId })).rejects.toThrow("FORBIDDEN");
  await expect(moderator.rpc("talk.dismissRequest", { connectionId })).rejects.toThrow("FORBIDDEN");
  expect(await ownMember(member)).toMatchObject({ canTalk: false });
  other.close();
  close();
}));

test("talk requests are rate limited", () => withServer(async (server, _owner, ownerWs) => {
  const { member, close } = await room(server, ownerWs);
  for (let index = 0; index < 6; index++) await member.rpc("talk.request", { message: `${index}` });
  await expect(member.rpc("talk.request", {})).rejects.toThrow("RATE_LIMITED");
  close();
}));

test("the server advertises talk power", () => withServer(async (server) => {
  const { payload } = await server.call<Record<string, unknown>>("/api/v1/server/info");
  expect(payload.talkPower).toBe(true);
}));
