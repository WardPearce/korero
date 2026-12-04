import { expect, test } from "bun:test";
import { fixture, type Device } from "../server";
import { LOBBY, roleIds } from "../../src/database";

type Server = Awaited<ReturnType<typeof fixture>>;
type Socket = Awaited<ReturnType<Server["ws"]>>;
type Channel = { id: string; neededTalkPower: number; canGrantTalk: boolean };
type State = { connectionId: string; channelId: string | null; channels: Channel[] };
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
