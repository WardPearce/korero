import { expect, test } from "bun:test";
import { roleIds } from "../../src/database";
import { Database } from "bun:sqlite";
import { join } from "node:path";
import { fixture, until, type Device } from "../server";

type Server = Awaited<ReturnType<typeof fixture>>;
type Socket = Awaited<ReturnType<Server["ws"]>>;
type Emoji = { id: string; kind: string; name: string; mime: string; size: number; width: number; height: number };

function chunk(type: string, data: Buffer = Buffer.alloc(0)) {
  const body = Buffer.concat([Buffer.from(type, "ascii"), data]);
  const head = Buffer.alloc(4);
  head.writeUInt32BE(data.length);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(Bun.hash.crc32(body) >>> 0);
  return Buffer.concat([head, body, crc]);
}

/** A PNG of exactly `size` bytes when `size` is given, padded with an ancillary text chunk. */
function png(width: number, height: number, size = 0) {
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr.set([8, 6, 0, 0, 0], 8);
  const parts = (padding: number) => [Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk("IHDR", ihdr),
    ...padding ? [chunk("teXt", Buffer.alloc(padding))] : [], chunk("IDAT", Buffer.from([1, 2, 3])), chunk("IEND")];
  const base = Buffer.concat(parts(0)).length;
  return Buffer.concat(parts(size ? size - base - 12 : 0));
}

const upload = (server: Server, device: Device, kind: string, name: string, image: Buffer) =>
  server.fail("/api/v1/emojis", { kind, name, data: image.toString("base64") }, device.accessToken);

async function session(run: (server: Server, owner: Device, connect: (device: Device) => Promise<Socket>) => Promise<void>,
  environment: Record<string, string> = {}) {
  const server = await fixture({ environment });
  const sockets: Socket[] = [];
  try {
    await run(server, await server.owner(), async (device) => {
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

const budget = { VOICE_LIMITS_STORED_CUSTOM_EMOJI_BYTES: "1048576", VOICE_LIMITS_CUSTOM_EMOJI_COUNT: "3" };

test("owner uploads an emoji; everyone sees it and can download it", () => session(async (server, owner, connect) => {
  const member = await server.register("Member");
  const memberSocket = await connect(member);
  const image = png(32, 32);
  const { status, payload } = await upload(server, owner, "emoji", "party", image);
  expect(status).toBe(200);
  const emoji = payload as unknown as Emoji;
  expect(emoji).toMatchObject({ kind: "emoji", name: "party", mime: "image/png", width: 32, height: 32, size: image.length });
  expect(emoji.id).toMatch(/^[0-9a-f-]{36}$/);
  const events = await until(() => memberSocket.received.filter(({ type }) => type === "emoji.updated"), (found) => found.length === 1);
  expect(events[0]!.payload).toMatchObject({ id: emoji.id, name: "party" });
  const download = await server.call<{ mime: string; data: string }>(`/api/v1/emojis/${emoji.id}`, undefined, member.accessToken);
  expect(download.response.headers.get("cache-control")).toBe("private, max-age=31536000, immutable");
  expect(download.payload).toEqual({ mime: "image/png", data: image.toString("base64") });
  const fresh = await connect(member);
  expect((fresh.state as unknown as { customEmojis: Emoji[] }).customEmojis.map(({ id }) => id)).toEqual([emoji.id]);
  expect((await server.call<{ customEmojiLimits: unknown }>("/api/v1/server/capabilities")).payload).toMatchObject({
    customEmojis: true, customEmojiLimits: { emojiBytes: 262144, stickerBytes: 524288, emojiSide: 128, stickerSide: 320 } });
  expect((await server.call("/api/v1/server/info")).payload).toMatchObject({ customEmojis: true,
    customEmojiLimits: { emojiBytes: 262144, stickerBytes: 524288, storageBytes: 67108864, count: 500 } });
}));

test("members without manageEmojis cannot upload, rename or delete", () => session(async (server, owner, connect) => {
  const member = await server.register("Member");
  const memberSocket = await connect(member);
  const { payload } = await upload(server, owner, "emoji", "party", png(16, 16));
  const { id } = payload as unknown as Emoji;
  expect((await upload(server, member, "emoji", "other", png(16, 16))).payload.error.code).toBe("FORBIDDEN");
  await expect(memberSocket.rpc("emoji.rename", { id, name: "renamed" })).rejects.toThrow("FORBIDDEN");
  await expect(memberSocket.rpc("emoji.delete", { id })).rejects.toThrow("FORBIDDEN");
}));

test("emoji over 128px or 256 KiB is rejected; a 320px sticker is accepted", () => session(async (server, owner) => {
  expect(await upload(server, owner, "emoji", "wide", png(129, 16))).toMatchObject({ status: 400, payload: { error: { code: "INVALID_REQUEST" } } });
  expect(await upload(server, owner, "emoji", "heavy", png(16, 16, 262145))).toMatchObject({ status: 400, payload: { error: { code: "INVALID_REQUEST" } } });
  expect(await upload(server, owner, "emoji", "exact", png(128, 128, 262144))).toMatchObject({ status: 200 });
  expect(await upload(server, owner, "sticker", "big", png(321, 16))).toMatchObject({ status: 400 });
  expect(await upload(server, owner, "sticker", "big", png(320, 320))).toMatchObject({ status: 200, payload: { kind: "sticker" } });
  expect(await upload(server, owner, "emoji", "notimage", Buffer.from("<svg/>"))).toMatchObject({ status: 400 });
}));

test("names are lowercase and unique per kind", () => session(async (server, owner) => {
  const image = png(16, 16);
  expect((await upload(server, owner, "emoji", "Party", image)).payload.error.code).toBe("INVALID_REQUEST");
  expect((await upload(server, owner, "emoji", "party", image)).status).toBe(200);
  expect(await upload(server, owner, "emoji", "party", image)).toMatchObject({ status: 409, payload: { error: { code: "CONFLICT" } } });
  expect((await upload(server, owner, "sticker", "party", image)).status).toBe(200);
}));

test("budget is exact", () => session(async (server, owner) => {
  const image = png(16, 16, 524288);
  expect(image.length).toBe(524288);
  expect((await upload(server, owner, "sticker", "one", image)).status).toBe(200);
  expect((await upload(server, owner, "sticker", "two", image)).status).toBe(200);
  const metrics = await server.call<{ storage: { customEmojis: { used: number } } }>("/api/v1/admin/metrics", undefined, owner.accessToken);
  expect(metrics.payload.storage.customEmojis.used).toBe(1048576);
  expect(await upload(server, owner, "emoji", "three", png(16, 16))).toMatchObject({ status: 429, payload: { error: { code: "LIMIT" } } });
}, budget));

test("count limit", () => session(async (server, owner) => {
  for (const name of ["aa", "bb", "cc"]) expect((await upload(server, owner, "emoji", name, png(16, 16))).status).toBe(200);
  expect(await upload(server, owner, "emoji", "dd", png(16, 16))).toMatchObject({ status: 429, payload: { error: { code: "LIMIT" } } });
}, budget));

test("rename keeps the id; delete broadcasts and frees budget", () => session(async (server, owner, connect) => {
  const member = await server.register("Member");
  const memberSocket = await connect(member);
  const ownerSocket = await connect(owner);
  const { payload } = await upload(server, owner, "emoji", "before", png(16, 16));
  const { id } = payload as unknown as Emoji;
  await ownerSocket.rpc("emoji.rename", { id, name: "after" });
  const list = await ownerSocket.rpc<{ customEmojis: Emoji[] }>("emoji.list");
  expect(list.customEmojis).toMatchObject([{ id, name: "after" }]);
  await expect(ownerSocket.rpc("emoji.rename", { id, name: "Bad" })).rejects.toThrow("INVALID_REQUEST");
  await ownerSocket.rpc("emoji.delete", { id });
  const deleted = await until(() => memberSocket.received.filter(({ type }) => type === "emoji.deleted"), (found) => found.length === 1);
  expect(deleted[0]!.payload).toEqual({ id });
  expect((await server.fail(`/api/v1/emojis/${id}`, undefined, member.accessToken)).payload.error.code).toBe("NOT_FOUND");
  await expect(ownerSocket.rpc("emoji.delete", { id })).rejects.toThrow("NOT_FOUND");
  const metrics = await server.call<{ storage: { customEmojis: { used: number; count: number } } }>("/api/v1/admin/metrics", undefined, owner.accessToken);
  expect(metrics.payload.storage.customEmojis).toMatchObject({ used: 0, count: 0 });
}));

test("losing manageEmojis mid-session revokes it", () => session(async (server, owner, connect) => {
  const member = await server.register("Member");
  const ownerSocket = await connect(owner);
  const memberSocket = await connect(member);
  const { id } = (await upload(server, owner, "emoji", "party", png(16, 16))).payload as unknown as Emoji;
  await ownerSocket.rpc("role.add", { accountId: member.account.id, role: roleIds.Administrator });
  await memberSocket.rpc("emoji.rename", { id, name: "granted" });
  await ownerSocket.rpc("role.remove", { accountId: member.account.id, role: roleIds.Administrator });
  await expect(memberSocket.rpc("emoji.delete", { id })).rejects.toThrow("FORBIDDEN");
}));

test("members send stickers and custom reactions, and history retains deleted references", () => session(async (server, owner, connect) => {
  const member = await server.register("Member");
  const reader = await connect(member);
  const manager = await connect(owner);
  const { channelId } = await manager.rpc<{ channelId: string }>("channel.create", { name: "Custom emoji" });
  await reader.rpc("channel.view", { channelId });
  const emoji = (await upload(server, owner, "emoji", "party", png(16, 16))).payload as unknown as Emoji;
  const sticker = (await upload(server, owner, "sticker", "party", png(160, 200))).payload as unknown as Emoji;

  const html = `<span data-emoji="${emoji.id}">:party:</span>`;
  const { messageId: textId } = await reader.rpc<{ messageId: string }>("message.send", { channelId, text: ":party:", html });
  const { messageId: stickerId } = await reader.rpc<{ messageId: string }>("message.send", { channelId, text: "", stickerId: sticker.id });
  const sent = await until(() => reader.received.find(({ type, payload }) => type === "message.created" && payload.id === stickerId), Boolean);
  expect(sent?.payload).toMatchObject({ stickerId: sticker.id, text: "" });
  await expect(reader.rpc("message.send", { channelId, text: "With text", stickerId: sticker.id })).rejects.toThrow("INVALID_REQUEST");
  await expect(reader.rpc("message.send", { channelId, text: "", stickerId: emoji.id })).rejects.toThrow("INVALID_REQUEST");
  await expect(reader.rpc("message.edit", { messageId: stickerId, text: "Changed sticker" })).rejects.toThrow("INVALID_REQUEST");

  const reaction = (id: string) => ({ channelId, messageId: textId, emoji: `custom:${id}`, reacted: true });
  await reader.rpc("message.react", reaction(emoji.id));
  await expect(reader.rpc("message.react", reaction(sticker.id))).rejects.toThrow("INVALID_REQUEST");
  await expect(reader.rpc("message.react", reaction(crypto.randomUUID()))).rejects.toThrow("INVALID_REQUEST");
  await manager.rpc("emoji.delete", { id: emoji.id });
  await manager.rpc("emoji.delete", { id: sticker.id });
  const history = () => reader.rpc<Record<string, unknown>[]>("message.history", { channelId });
  expect(await history()).toEqual(expect.arrayContaining([
    expect.objectContaining({ id: textId, html, reactions: [{ emoji: `custom:${emoji.id}`, count: 1, me: true }] }),
    expect.objectContaining({ id: stickerId, stickerId: sticker.id }),
  ]));
  await reader.rpc("message.react", { ...reaction(emoji.id), reacted: false });
  expect((await history()).find(({ id }) => id === textId)).not.toHaveProperty("reactions");
}));

test("stickers work in live chat and can be replied to without stored history", () => session(async (server, owner, connect) => {
  const reader = await connect(await server.register("Member"));
  const manager = await connect(owner);
  const { channelId } = await manager.rpc<{ channelId: string }>("channel.create", { name: "Live stickers" });
  await reader.rpc("channel.view", { channelId });
  const sticker = (await upload(server, owner, "sticker", "party", png(160, 200))).payload as unknown as Emoji;
  const { messageId } = await reader.rpc<{ messageId: string }>("message.send", { channelId, text: "", stickerId: sticker.id });
  await reader.rpc("message.send", { channelId, text: "Nice!", replyTo: messageId });
  const reply = await until(() => reader.received.find(({ type, payload }) => type === "message.created" && payload.text === "Nice!"), Boolean);
  expect(reply?.payload.replyTo).toMatchObject({ id: messageId, stickerId: sticker.id });
  expect(await reader.rpc<unknown[]>("message.history", { channelId })).toEqual([]);
  expect(await reader.rpc("emoji.list")).toMatchObject({ customEmojis: [{ id: sticker.id }] });
}, { VOICE_MESSAGING_PERSISTENCE: "false" }));

test("larger emoji upload caps work independently of the sticker cap", () => session(async (server, owner) => {
  const largeEmoji = png(16, 16, 65536);
  expect(await upload(server, owner, "emoji", "larger", largeEmoji)).toMatchObject({ status: 200 });
  expect(await upload(server, owner, "sticker", "smaller", largeEmoji))
    .toMatchObject({ status: 400, payload: { error: { code: "INVALID_REQUEST" } } });
}, { VOICE_LIMITS_CUSTOM_EMOJI_BYTES: "65536", VOICE_LIMITS_CUSTOM_STICKER_BYTES: "16384" }));

test("large catalogs stay out of snapshots and can be loaded or paged by any member", () => session(async (server, owner, connect) => {
  const member = await server.register("Member");
  const first = await upload(server, owner, "emoji", "first", png(16, 16));
  expect(first.status).toBe(200);
  using sqlite = new Database(join(server.directory, "server.db"));
  const insert = sqlite.prepare("INSERT INTO custom_emojis SELECT ?, kind, ?, mime, size, width, height, animated, data, created_by, created_at FROM custom_emojis WHERE name = 'first'");
  sqlite.transaction(() => {
    for (let index = 0; index < 500; index++) insert.run(crypto.randomUUID(), `test_${index}`);
  })();
  const reader = await connect(member);
  expect(reader.state).toHaveProperty("customEmojiCatalog", true);
  expect(reader.state).not.toHaveProperty("customEmojis");
  const path = "/api/v1/emojis";
  expect((await server.fail(path)).status).toBe(401);
  const list = await server.call<{ customEmojis: Emoji[] }>(path, undefined, member.accessToken);
  expect(list.payload.customEmojis).toHaveLength(501);
  const firstPage = await reader.rpc<{ customEmojis: Emoji[]; next?: string }>("emoji.list");
  const remaining = await reader.rpc<{ customEmojis: Emoji[]; next?: string }>("emoji.list", { after: firstPage.next });
  expect(firstPage.customEmojis).toHaveLength(500);
  expect(firstPage.next).toBe(firstPage.customEmojis.at(-1)?.id);
  expect(remaining.customEmojis).toHaveLength(1);
  expect(remaining.next).toBeUndefined();
  expect([...firstPage.customEmojis, ...remaining.customEmojis].map(({ id }) => id))
    .toEqual(list.payload.customEmojis.map(({ id }) => id).sort());
}, { VOICE_LIMITS_CUSTOM_EMOJI_COUNT: "501" }));
