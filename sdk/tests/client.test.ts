import { expect, spyOn, test } from "bun:test";
import { Channel, ChannelMessage, KoreroClient, PROTOCOL_VERSION, ServerOutdatedError, E2eeUnsupportedError, requestError, generateIdentity, type CustomEmoji, type DeviceIdentity, type ServerSocket, type Snapshot, type Transport, type TypingEntry, typingExpiryMs } from "../src/index.js";

test("follows a channel, handles live messages, and uses channel and message actions", async () => {
  const origin = "https://korero.example";
  const account = { id: "account", displayName: "Bot", role: "Member" };
  const snapshot: Snapshot = {
    account, connectionId: "connection", channelId: null, channels: [], members: [], presence: [], serverPermissions: [], roles: [],
    customEmojiCatalog: true,
  };
  const emoji: CustomEmoji = {
    id: "1e5aa447-c509-4090-8faa-63f277acbcae",
    kind: "emoji", name: "party", mime: "image/gif", animated: true, size: 64, width: 1, height: 1, createdBy: account.id, createdAt: 1000,
  };
  const list = Promise.withResolvers<Response>();
  const requests: { type: string; payload: unknown }[] = [];
  const authHeaders: (string | null)[] = [];
  const transport: Transport = {
    async fetch(input, init) {
      const request = new Request(input, init);
      const { pathname } = new URL(request.url);
      if (pathname === "/api/v1/server/info") return Response.json({ serverId: "server" });
      if (pathname === "/api/v1/auth/identity/challenge") {
        return Response.json({ ...await request.json(), id: "challenge", serverId: "server", binding: "", expiresAt: Date.now() + 60000 });
      }
      if (pathname === "/api/v1/auth/identity/login") {
        const proof = await request.json();
        expect(proof.id).toBe("challenge");
        expect(proof.signature).toBeString();
        return Response.json({ account, accessToken: "access", refreshToken: "refresh", accessExpiresAt: Date.now() + 60000 });
      }
      authHeaders.push(request.headers.get("authorization"));
      if (pathname === "/api/v1/auth/connection-ticket") return Response.json({ ticket: "one-time-ticket" });
      if (pathname === "/api/v1/emojis") return list.promise;
      if (pathname === "/api/v1/auth/logout") return Response.json({});
      throw new Error(`Unexpected HTTP request ${pathname}`);
    },
    openSocket(url) {
      expect(url).toBe("wss://korero.example/api/v1/ws");
      queueMicrotask(() => socket.onopen?.());
      return socket;
    },
  };
  function receive(frame: object) {
    socket.onmessage?.({ data: JSON.stringify({ version: 1, ...frame }) });
  }
  const socket: ServerSocket = {
    readyState: 1,
    onopen: null,
    onmessage: null,
    onerror: null,
    onclose: null,
    close() { socket.onclose?.(); },
    send(data) {
      const { id, type, payload } = JSON.parse(String(data));
      requests.push({ type, payload });
      const response = type === "connection.authenticate" ? snapshot
        : type === "message.send" ? { messageId: "sent" }
        : type === "message.history" || type === "direct.pending" ? [] : {};
      queueMicrotask(() => receive({ type: "response", id, success: true, payload: response }));
    },
  };

  const client = new KoreroClient(origin, { transport });
  const ready: Snapshot[] = [];
  client.once("ready", (state) => ready.push(state));
  try {
    await client.connect({ identity: await generateIdentity(), deviceName: "Test bot" });
    expect(ready).toEqual([snapshot]);
    expect(client.state.phase).toBe("online");

    const renamed = { ...emoji, name: "party_blob" };
    receive({ type: "emoji.updated", payload: renamed });
    const loaded = new Promise<void>((resolve) => client.once("state", () => resolve()));
    list.resolve(Response.json({ customEmojis: [emoji] }));
    await loaded;
    expect(client.state.snapshot?.customEmojis).toEqual([renamed]);
    receive({ type: "emoji.deleted", payload: { id: emoji.id } });
    expect(client.state.snapshot?.customEmojis).toEqual([]);

    const channel = new Channel("channel", client);
    await channel.follow();
    expect(await client.channel(channel.id).send("Hello")).toEqual({ messageId: "sent" });
    const stickerId = "f8a29396-d1df-4028-9402-43cb7b6ef001";
    expect(await client.channel(channel.id).send({ text: "", stickerId })).toEqual({ messageId: "sent" });

    const received: ChannelMessage[] = [];
    const onMessage = (message: ChannelMessage) => received.push(message);
    client.on("messageCreate", onMessage);
    const payload = { id: "sent", channelId: channel.id, senderId: account.id, createdAt: Date.now(), text: "Hello" };
    receive({ type: "message.created", payload });
    receive({ type: "message.created", payload });
    expect(received.map(({ text }) => text)).toEqual(["Hello"]);
    expect(received[0]?.channel.id).toBe(channel.id);
    await received[0]?.edit("Edited");
    client.off("messageCreate", onMessage);
    receive({ type: "message.created", payload: { ...payload, id: "second" } });
    expect(received).toHaveLength(1);

    expect(requests).toContainEqual({ type: "channel.view", payload: { channelId: channel.id } });
    expect(requests).toContainEqual({ type: "message.send", payload: { channelId: channel.id, text: "Hello" } });
    expect(requests).toContainEqual({ type: "message.send", payload: { channelId: channel.id, text: "", stickerId } });
    expect(requests).toContainEqual({ type: "message.edit", payload: { messageId: "sent", text: "Edited" } });
  } finally {
    await client.disconnect();
  }
  expect(authHeaders).toEqual(["Bearer access", "Bearer access", "Bearer access"]);
  expect(client.state.phase).toBe("offline");
});

test("acknowledges short offline pages and keeps fetching until the queue is empty", async () => {
  const account = { id: "account", displayName: "Bot", role: "Member" };
  const snapshot: Snapshot = { account, connectionId: "connection", channelId: null, channels: [], members: [], presence: [],
    serverPermissions: [], roles: [] };
  const messages = ["one", "two", "three"].map((id, createdAt) => ({ id, createdAt, senderId: "friend", recipientId: account.id,
    nonce: "nonce", ciphertext: "ciphertext", signature: "signature" }));
  const pages = [...messages.map((message) => [message]), []];
  const acknowledged: string[][] = [];
  const drained = Promise.withResolvers<void>();
  const socket: ServerSocket = {
    readyState: 1, onopen: null, onmessage: null, onerror: null, onclose: null,
    close() { socket.onclose?.(); },
    send(data) {
      const { id, type, payload } = JSON.parse(String(data));
      const page = type === "direct.pending" ? pages.shift() : undefined;
      if (type === "direct.ack") acknowledged.push(payload.ids);
      queueMicrotask(() => {
        const response = type === "connection.authenticate" ? snapshot : page ?? {};
        socket.onmessage?.({ data: JSON.stringify({ version: 1, type: "response", id, success: true, payload: response }) });
        if (page?.length === 0) drained.resolve();
      });
    },
  };
  const transport: Transport = {
    async fetch(input, init) {
      const request = new Request(input, init);
      switch (new URL(request.url).pathname) {
        case "/api/v1/auth/identity/challenge": return Response.json({ ...await request.json(), id: "challenge", serverId: "server", binding: "", expiresAt: Date.now() + 60000 });
        case "/api/v1/auth/identity/login": return Response.json({ account, accessToken: "a", refreshToken: "r", accessExpiresAt: Date.now() + 60000 });
        case "/api/v1/auth/connection-ticket": return Response.json({ ticket: "ticket" });
        default: return Response.json({});
      }
    },
    openSocket() {
      queueMicrotask(() => socket.onopen?.());
      return socket;
    },
  };
  const client = new KoreroClient("https://korero.example", { transport });
  try {
    await client.connect({ serverId: "server", identity: await generateIdentity(), deviceName: "Test bot" });
    const completed = await Promise.race([drained.promise.then(() => true), Bun.sleep(250).then(() => false)]);
    expect(completed).toBe(true);
    expect(client.state.directMessages).toEqual(messages);
    expect(acknowledged).toEqual(messages.map(({ id }) => [id]));
  } finally { await client.disconnect(); }
});

test("tracks typing pings, clears them when that member's message arrives, and drops purged messages", async () => {
  const origin = "https://korero.example";
  const account = { id: "account", displayName: "Bot", role: "Member" };
  const snapshot: Snapshot = {
    account, connectionId: "connection", channelId: null, channels: [], members: [], presence: [], serverPermissions: [], roles: [],
  };
  const requests: { type: string; payload: unknown }[] = [];
  const socket: ServerSocket = {
    readyState: 1, onopen: null, onmessage: null, onerror: null, onclose: null,
    close() { socket.onclose?.(); },
    send(data) {
      const { id, type, payload } = JSON.parse(String(data));
      requests.push({ type, payload });
      const response = type === "connection.authenticate" ? snapshot
        : type === "message.history" || type === "direct.pending" ? [] : {};
      queueMicrotask(() => receive({ type: "response", id, success: true, payload: response }));
    },
  };
  function receive(frame: object) {
    socket.onmessage?.({ data: JSON.stringify({ version: 1, ...frame }) });
  }
  const transport: Transport = {
    async fetch(input, init) {
      const request = new Request(input, init);
      const { pathname } = new URL(request.url);
      if (pathname === "/api/v1/server/info") return Response.json({ serverId: "server" });
      if (pathname === "/api/v1/auth/identity/challenge") {
        return Response.json({ ...await request.json(), id: "challenge", serverId: "server", binding: "", expiresAt: Date.now() + 60000 });
      }
      if (pathname === "/api/v1/auth/identity/login") {
        return Response.json({ account, accessToken: "access", refreshToken: "refresh", accessExpiresAt: Date.now() + 60000 });
      }
      if (pathname === "/api/v1/auth/connection-ticket") return Response.json({ ticket: "one-time-ticket" });
      if (pathname === "/api/v1/auth/logout") return Response.json({});
      throw new Error(`Unexpected HTTP request ${pathname}`);
    },
    openSocket() {
      queueMicrotask(() => socket.onopen?.());
      return socket;
    },
  };
  const client = new KoreroClient(origin, { transport });
  const pings: TypingEntry[] = [];
  client.on("typing", (entry) => pings.push(entry));
  const clock = spyOn(Date, "now");
  try {
    await client.connect({ identity: await generateIdentity(), deviceName: "Test bot" });
    await new Channel("channel", client).follow();
    const alice = { channelId: "channel", accountId: "alice", displayName: "Alice" };
    clock.mockReturnValue(1000);
    receive({ type: "chat.typing", payload: alice });
    expect(client.state.typing).toEqual([{ ...alice, at: 1000 }]);
    expect(pings).toEqual([{ ...alice, at: 1000 }]);
    clock.mockReturnValue(2000);
    receive({ type: "chat.typing", payload: alice });
    expect(client.state.typing).toEqual([{ ...alice, at: 2000 }]);
    receive({ type: "chat.typing", payload: { channelId: "channel", accountId: account.id, displayName: "Bot" } });
    expect(client.state.typing).toHaveLength(1);
    receive({ type: "chat.typing", payload: { accountId: "bob", displayName: "Bob" } });
    expect(client.state.typing).toEqual([{ ...alice, at: 2000 }, { accountId: "bob", displayName: "Bob", at: 2000 }]);

    receive({ type: "message.created", payload: { id: "m1", channelId: "channel", senderId: "alice", createdAt: 2000, text: "Hi" } });
    expect(client.state.typing).toEqual([{ accountId: "bob", displayName: "Bob", at: 2000 }]);
    receive({ type: "direct.created", payload: { id: "d1", senderId: "bob", recipientId: account.id, createdAt: 2000,
      nonce: "x", ciphertext: "x", signature: "x" } });
    expect(client.state.typing).toEqual([]);

    // A kick, ban or account deletion drops everything the account sent.
    const purged: { accountId: string }[] = [];
    client.on("messagesPurged", (event) => purged.push(event));
    receive({ type: "message.created", payload: { id: "m2", channelId: "channel", senderId: "bob", createdAt: 2000, text: "Hey" } });
    receive({ type: "messages.purged", payload: { accountId: "alice" } });
    expect(client.state.messages?.map(({ id }) => id)).toEqual(["m2"]);
    expect(client.state.directMessages?.map(({ id }) => id)).toEqual(["d1"]);
    receive({ type: "messages.purged", payload: { accountId: "bob" } });
    expect(client.state.messages).toEqual([]);
    expect(client.state.directMessages).toEqual([]);
    expect(purged).toEqual([{ accountId: "alice" }, { accountId: "bob" }]);

    receive({ type: "chat.typing", payload: alice });
    clock.mockReturnValue(2000 + typingExpiryMs + 1);
    receive({ type: "chat.typing", payload: { channelId: "channel", accountId: "carol", displayName: "Carol" } });
    expect(client.state.typing).toEqual([{ channelId: "channel", accountId: "carol", displayName: "Carol", at: 2000 + typingExpiryMs + 1 }]);

    clock.mockRestore();
    expect(await client.typing({ channelId: "channel" })).toEqual({});
    expect(requests).toContainEqual({ type: "chat.typing", payload: { channelId: "channel" } });
  } finally {
    clock.mockRestore();
    await client.disconnect();
  }
  expect(client.state.typing ?? []).toEqual([]);
});

test("connecting to a server without protocol 2 fails with ServerOutdatedError", async () => {
  const account = { id: "account", displayName: "Bot", role: "00000000-0000-4000-8000-000000000101" };
  const offered: unknown[] = [];
  const socket: ServerSocket = {
    readyState: 1, onopen: null, onmessage: null, onerror: null, onclose: null,
    close() { socket.onclose?.(); },
    send(data) {
      const { id, type, payload } = JSON.parse(String(data));
      if (type !== "connection.authenticate") throw new Error(`Unexpected request ${type}`);
      offered.push(payload.versions);
      // A protocol 1 server rejects every other version.
      queueMicrotask(() => socket.onmessage?.({ data: JSON.stringify({ version: 1, type: "response", id, success: false,
        error: { code: "VERSION_UNSUPPORTED", message: "Unsupported protocol version." } }) }));
    },
  };
  const transport: Transport = {
    async fetch(input, init) {
      const request = new Request(input, init);
      const { pathname } = new URL(request.url);
      if (pathname === "/api/v1/server/info") return Response.json({ serverId: "server" });
      if (pathname === "/api/v1/auth/identity/challenge") {
        return Response.json({ ...await request.json(), id: "challenge", serverId: "server", binding: "", expiresAt: Date.now() + 60000 });
      }
      if (pathname === "/api/v1/auth/identity/login") {
        return Response.json({ account, accessToken: "access", refreshToken: "refresh", accessExpiresAt: Date.now() + 60000 });
      }
      if (pathname === "/api/v1/auth/connection-ticket") return Response.json({ ticket: "one-time-ticket" });
      if (pathname === "/api/v1/auth/logout") return Response.json({});
      throw new Error(`Unexpected HTTP request ${pathname}`);
    },
    openSocket() {
      queueMicrotask(() => socket.onopen?.());
      return socket;
    },
  };
  const client = new KoreroClient("https://old.example", { transport });
  const attempt = client.connect({ identity: await generateIdentity(), deviceName: "Test bot" });
  await expect(attempt).rejects.toBeInstanceOf(ServerOutdatedError);
  await expect(attempt).rejects.toThrow("This server runs an older version of Korero. Ask its admin to update it.");
  expect(offered).toEqual([[PROTOCOL_VERSION]]);
  expect(PROTOCOL_VERSION).toBe(2);
  expect(client.state).toMatchObject({ phase: "error", error: "This server runs an older version of Korero. Ask its admin to update it." });
});

async function authenticatePayload(media?: { voiceE2ee?: boolean }, options: {
  opened?: unknown[];
  identity?: DeviceIdentity;
  serverVoiceE2ee?: boolean;
  knownServerId?: boolean;
  infoFails?: boolean;
} = {}) {
  const { opened, identity, serverVoiceE2ee, knownServerId, infoFails } = options;
  const account = { id: "account", displayName: "Bot", role: "00000000-0000-4000-8000-000000000101" };
  const snapshot: Snapshot = { account, connectionId: "connection", channelId: opened ? "voice" : null, channels: [], members: [], presence: [],
    serverPermissions: [], roles: [] };
  let offered: unknown;
  let infoRequests = 0;
  const socket: ServerSocket = {
    readyState: 1, onopen: null, onmessage: null, onerror: null, onclose: null,
    close() { socket.onclose?.(); },
    send(data) {
      const { id, type, payload } = JSON.parse(String(data));
      if (type === "connection.authenticate") offered = payload;
      if (type === "connection.authenticate" && serverVoiceE2ee !== true && "features" in payload) {
        queueMicrotask(() => socket.onmessage?.({ data: JSON.stringify({
          version: 1, type: "response", id, success: false, error: { code: "INVALID_REQUEST", message: "Unexpected features" },
        }) }));
        return;
      }
      const response = type === "connection.authenticate" ? snapshot : type === "message.history" || type === "direct.pending" ? [] : {};
      queueMicrotask(() => socket.onmessage?.({ data: JSON.stringify({ version: 1, type: "response", id, success: true, payload: response }) }));
    },
  };
  const transport: Transport = {
    async fetch(input, init) {
      const request = new Request(input, init);
      const { pathname } = new URL(request.url);
      if (pathname === "/api/v1/server/info") {
        infoRequests++;
        if (infoFails) throw new Error("Server information unavailable");
        return Response.json({ serverId: "server", voiceE2ee: serverVoiceE2ee });
      }
      if (pathname === "/api/v1/auth/identity/challenge") {
        return Response.json({ ...await request.json(), id: "challenge", serverId: "server", binding: "", expiresAt: Date.now() + 60000 });
      }
      if (pathname === "/api/v1/auth/identity/login") {
        return Response.json({ account, accessToken: "access", refreshToken: "refresh", accessExpiresAt: Date.now() + 60000 });
      }
      if (pathname === "/api/v1/auth/connection-ticket") return Response.json({ ticket: "one-time-ticket" });
      if (pathname === "/api/v1/auth/logout") return Response.json({});
      return Response.json({});
    },
    openSocket() {
      queueMicrotask(() => socket.onopen?.());
      return socket;
    },
  };
  const adapter = media && { ...media, resume() {}, stop() {}, open: (...args: unknown[]) => {
    if (!opened) throw new Error("Unexpected voice");
    opened.push(args[5]);
    return { channelId: "voice", voice: "idle" as const, error: null, update() {}, event() {}, setVolume() {}, close() {} };
  } };
  const client = new KoreroClient("https://voice.example", { transport, media: adapter });
  try {
    await client.connect({ identity: identity ?? await generateIdentity(), deviceName: "Test bot", serverId: knownServerId ? "server" : undefined });
  } finally {
    await client.disconnect();
  }
  expect(infoRequests).toBe(!knownServerId || media?.voiceE2ee === true ? 1 : 0);
  return offered;
}

test("authenticate offers voice E2EE only when both peers support it", async () => {
  const options = { serverVoiceE2ee: true, knownServerId: true };
  const base = { ticket: "one-time-ticket", versions: [PROTOCOL_VERSION] };
  expect(await authenticatePayload({ voiceE2ee: true }, options)).toEqual({ ...base, features: ["voiceE2ee"] });
  expect(await authenticatePayload({ voiceE2ee: false }, options)).toEqual(base);
  expect(await authenticatePayload(undefined, options)).toEqual(base);
});

test("capable media adapters authenticate with older strict servers", async () => {
  expect(await authenticatePayload({ voiceE2ee: true })).toEqual({ ticket: "one-time-ticket", versions: [PROTOCOL_VERSION] });
});

test("failed optional capability discovery preserves authentication", async () => {
  expect(await authenticatePayload({ voiceE2ee: true }, { knownServerId: true, infoFails: true }))
    .toEqual({ ticket: "one-time-ticket", versions: [PROTOCOL_VERSION] });
});

test("voice opens with the server ID and the identity the session signed in with", async () => {
  const identity = await generateIdentity();
  const opened: unknown[] = [];
  await authenticatePayload({ voiceE2ee: true }, { opened, identity, serverVoiceE2ee: true });
  expect(opened).toEqual([{ serverId: "server", identity }]);
});

test("E2EE_UNSUPPORTED errors become E2eeUnsupportedError", () => {
  const error = requestError({ value: { error: { code: "E2EE_UNSUPPORTED", message: "Nope" } } });
  expect(error).toBeInstanceOf(E2eeUnsupportedError);
  expect(error.code).toBe("E2EE_UNSUPPORTED");
  expect(requestError({ value: { error: { code: "OTHER", message: "x" } } })).not.toBeInstanceOf(E2eeUnsupportedError);
});
