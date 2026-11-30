import { expect, test } from "bun:test";
import { roleIds } from "../../src/database";
import { fixture, testIdentity, until, type Device } from "../server";

type Server = Awaited<ReturnType<typeof fixture>>;
type Socket = Awaited<ReturnType<Server["ws"]>>;
const typing = (socket: Socket) => socket.received.filter(({ type }) => type === "chat.typing");

async function session(run: (server: Server, connect: (device: Device) => Promise<Socket>) => Promise<void>) {
  const server = await fixture();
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

async function restrictedChannel(server: Server, connect: (device: Device) => Promise<Socket>) {
  const owner = await server.owner();
  const readerDevice = await server.register("Reader");
  const blockedDevice = await server.register("Blocked");
  const sender = await connect(owner);
  const senderOtherDevice = await connect(owner);
  const reader = await connect(readerDevice);
  const blocked = await connect(blockedDevice);
  await sender.rpc("role.add", { accountId: readerDevice.account.id, role: roleIds.Moderator });
  const { channelId } = await sender.rpc<{ channelId: string }>("channel.create", { name: "Typing" });
  await sender.rpc("channel.override", { channelId, role: roleIds.Member, permission: "text", allow: false });
  await sender.rpc("channel.override", { channelId, role: roleIds.Moderator, permission: "text", allow: true });
  await reader.rpc("channel.view", { channelId });
  await blocked.rpc("channel.view", { channelId }).catch(() => {});
  return { owner, channelId, sender, senderOtherDevice, reader, blocked };
}

test("channel typing reaches readers only, never the sender's devices", () => session(async (server, connect) => {
  const { owner, channelId, sender, senderOtherDevice, reader, blocked } = await restrictedChannel(server, connect);
  expect(await sender.rpc("chat.typing", { channelId })).toEqual({});
  const events = await until(() => typing(reader), (events) => events.length >= 1);
  expect(events).toHaveLength(1);
  expect(events[0]!.payload).toEqual({ channelId, accountId: owner.account.id, displayName: "Owner" });
  expect(typing(blocked)).toHaveLength(0);
  expect(typing(senderOtherDevice)).toHaveLength(0);
  expect(typing(sender)).toHaveLength(0);
}));

test("non-readers cannot send channel typing", () => session(async (server, connect) => {
  const { channelId, blocked } = await restrictedChannel(server, connect);
  await expect(blocked.rpc("chat.typing", { channelId })).rejects.toThrow("FORBIDDEN");
  await expect(blocked.rpc("chat.typing", { channelId: crypto.randomUUID() })).rejects.toThrow("NOT_FOUND");
}));

test("direct typing reaches only the recipient's devices", () => session(async (server, connect) => {
  const alice = await server.owner();
  const identity = testIdentity();
  const bob = await server.register("Bobby", identity);
  const carol = await server.register("Carol");
  const { payload: bobSecond } = await server.call<Device>("/api/v1/auth/identity/login", await server.proof("login", identity));
  const sender = await connect(alice);
  const recipient = await connect(bob);
  const recipientOther = await connect(bobSecond);
  const bystander = await connect(carol);

  expect(await sender.rpc("chat.typing", { accountId: bob.account.id })).toEqual({});
  for (const socket of [recipient, recipientOther]) {
    const events = await until(() => typing(socket), (events) => events.length >= 1);
    expect(events).toHaveLength(1);
    expect(events[0]!.payload).toEqual({ accountId: alice.account.id, displayName: "Owner" });
  }
  expect(typing(bystander)).toHaveLength(0);
  expect(typing(sender)).toHaveLength(0);
  await expect(sender.rpc("chat.typing", { accountId: alice.account.id })).rejects.toThrow("INVALID_REQUEST");

  recipient.close();
  recipientOther.close();
  await Promise.all([recipient.closed, recipientOther.closed]);
  await until(() => sender.received.some(({ type, payload }) => type === "presence.offline" && payload.accountId === bob.account.id), Boolean);
  expect(await sender.rpc("chat.typing", { accountId: bob.account.id })).toEqual({});
}));

test("typing is rate limited per account", () => session(async (server, connect) => {
  const alice = await server.owner();
  const bob = await server.register("Bobby");
  const sender = await connect(alice);
  const results = await Promise.allSettled(Array.from({ length: 41 }, () => sender.rpc("chat.typing", { accountId: bob.account.id })));
  const rejected = results.filter((result): result is PromiseRejectedResult => result.status === "rejected");
  expect(rejected.length).toBeGreaterThan(0);
  expect(String(rejected[0]!.reason)).toContain("RATE_LIMITED");
}));

test("server info advertises typing indicators", async () => {
  const server = await fixture();
  try {
    const { payload } = await server.call<{ typingIndicators?: boolean }>("/api/v1/server/info");
    expect(payload.typingIndicators).toBe(true);
  } finally { await server.cleanup(); }
});
