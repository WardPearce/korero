/**
 * Opt-in end-to-end test: runs the real bot process against a local Korero server and drives it through chat.
 *
 *   KORERO_LIVE_TEST=1 npm run test:live
 *
 * yt-dlp is replaced by tests/fixtures/fake-yt-dlp.mjs, which serves sine tones through the same `-J` and `-o -`
 * interface, so the test needs FFmpeg with libopus but no YouTube access. Set YTDLP_BIN, DENO_BIN and
 * KORERO_LIVE_YOUTUBE=1 to also play a real YouTube search. Set KORERO_LIVE_DOCKER_IMAGE=<image> to run the bot from its
 * container image instead (with --test-name-pattern="first accessible|real YouTube|SIGTERM", since the image has no fake yt-dlp).
 */
import assert from "node:assert/strict";
import { spawn, type ChildProcess } from "node:child_process";
import { chmod, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { after, before, describe, it } from "node:test";
import { generateIdentity, KoreroClient, type ChannelMessage, type DeviceIdentity, type Snapshot } from "korero-chat";
import { createTransport } from "../../src/bot/transport.ts";
import { dominantFrequency, Listener, rms } from "./receiver.ts";
import { startLocalServer, type LocalServer } from "./server.ts";

const enabled = process.env.KORERO_LIVE_TEST === "1";
const dockerImage = process.env.KORERO_LIVE_DOCKER_IMAGE;
/** Real YouTube playback: opt in, or implied when testing the Docker image (which has no fake yt-dlp). */
const youtube = process.env.KORERO_LIVE_YOUTUBE === "1" || Boolean(dockerImage);
process.once("beforeExit", (code) => process.exit(code));
const sleep = (ms: number) => new Promise((done) => setTimeout(done, ms));
const root = resolve(import.meta.dirname, "../..");

describe("music bot end to end", { skip: !enabled && "set KORERO_LIVE_TEST=1" }, () => {
  let server: LocalServer;
  let owner: KoreroClient;
  let ownerIdentity: DeviceIdentity;
  let bot: ChildProcess;
  let dataDir: string;
  let lobby: string;
  /** The channel the bot is in, where it takes commands and replies. */
  let botChannel: string;
  let botAccountId: string | undefined;
  const replies: string[] = [];
  let botLog = "";

  async function reply(matcher: RegExp, timeoutMs = 30_000) {
    const deadline = Date.now() + timeoutMs;
    while (Date.now() < deadline) {
      const found = replies.find((text) => matcher.test(text));
      if (found) {
        replies.splice(replies.indexOf(found), 1);
        return found;
      }
      await sleep(50);
    }
    throw new Error(`No bot reply matched ${matcher}. Replies: ${JSON.stringify(replies)}\nBot log:\n${botLog.slice(-3000)}`);
  }

  async function command(text: string) {
    await owner.channel(botChannel).send(text);
  }

  async function listen(seconds: number) {
    const listener = new Listener(owner);
    try {
      await listener.start(await botConnection());
      await sleep(1200);
      listener.reset();
      await sleep(seconds * 1000);
      return listener.heard();
    } finally {
      listener.close();
    }
  }

  async function botConnection() {
    const deadline = Date.now() + 15_000;
    while (Date.now() < deadline) {
      const state = await owner.rpc<Snapshot>("state.get");
      const member = state.members.find((entry) => entry.accountId === botAccountId);
      if (member) return member.connectionId;
      await sleep(200);
    }
    throw new Error("The bot never joined the voice channel");
  }

  /** The bot's messages; it answers slow commands by editing a placeholder, so edits count as replies too. */
  const botMessages = new Set<string>();
  /** The bot's formatted messages as the server stored them, by their plain text. */
  const markup = new Map<string, ChannelMessage["data"]>();

  function onMessage(message: ChannelMessage) {
    if (message.channel.id !== botChannel || message.senderId === owner.state.snapshot?.account.id) return;
    botAccountId ??= message.senderId;
    if (message.senderId !== botAccountId) return;
    botMessages.add(message.id);
    replies.push(message.text);
    if (message.data.html) markup.set(message.text, message.data);
  }

  function onEdit(edit: { id: string; text: string }) {
    if (botMessages.has(edit.id)) replies.push(edit.text);
  }

  before(async () => {
    server = await startLocalServer();
    ownerIdentity = await generateIdentity();
    owner = new KoreroClient(server.origin, { transport: createTransport({ fingerprint: server.fingerprint }) });
    await owner.connect({ identity: ownerIdentity, deviceName: "Owner",
      action: { operation: "bootstrap", displayName: "Owner", token: server.setupToken } });
    lobby = (owner.state.snapshot as Snapshot).channels.find(({ name }) => name === "Lobby")!.id;
    botChannel = lobby;
    await owner.channel(lobby).join();
    owner.on("messageCreate", onMessage);
    owner.on("messageUpdate", onEdit);
    dataDir = await mkdtemp(join(tmpdir(), "korero-music-bot-"));
    const fake = join(root, "tests/fixtures/fake-yt-dlp.mjs");
    await chmod(fake, 0o755);
    const ownerId = owner.state.snapshot!.account.id;
    // No KORERO_TLS_FINGERPRINT: the bot trusts the local server's self-signed certificate on first use.
    const settings: Record<string, string> = { KORERO_SERVER_URL: server.origin, BOT_ALLOWED_ACCOUNT_IDS: ownerId,
      KORERO_DISPLAY_NAME: "Music Bot", LOG_LEVEL: "debug", IDLE_DISCONNECT_SECONDS: "0", FAKE_DURATION: "120",
      MAX_PLAYLIST_ITEMS: "3", COMMANDS_PER_MINUTE: "500", EXTRACT_PER_MINUTE: "100" };
    if (dockerImage) {
      // The image's own yt-dlp, Deno and FFmpeg; host networking reaches the server on 127.0.0.1.
      bot = spawn("docker", ["run", "--rm", "--init", "--network", "host", "--read-only", "--tmpfs", "/tmp", "--tmpfs", "/data:uid=1000,gid=1000",
        "--cap-drop", "ALL", "--security-opt", "no-new-privileges", "--stop-timeout", "10",
        ...Object.entries(settings).flatMap(([key, value]) => ["-e", `${key}=${value}`]), dockerImage], { stdio: ["ignore", "pipe", "pipe"] });
    } else {
      bot = spawn(process.execPath, [join(root, "src/index.ts")], {
        cwd: root, stdio: ["ignore", "pipe", "pipe"],
        env: { ...process.env, ...settings, BOT_DATA_DIR: dataDir, YTDLP_BIN: youtube ? process.env.YTDLP_BIN ?? "yt-dlp" : fake },
      });
    }
    for (const stream of [bot.stdout!, bot.stderr!]) stream.setEncoding("utf8").on("data", (chunk: string) => { botLog = (botLog + chunk).slice(-20_000); });
    const deadline = Date.now() + 20_000;
    while (!/Ready/.test(botLog)) {
      if (Date.now() > deadline || bot.exitCode !== null) throw new Error(`The bot did not start:\n${botLog}`);
      await sleep(100);
    }
  });

  after(async () => {
    if (bot && bot.exitCode === null) {
      bot.kill("SIGTERM");
      await Promise.race([new Promise((done) => bot.once("exit", done)), sleep(12_000)]);
    }
    await owner?.disconnect().catch(() => {});
    await server?.stop();
    if (dataDir) await rm(dataDir, { recursive: true, force: true });
  });

  it("joins the first accessible channel on start and answers commands there", async () => {
    await command("!help");
    assert.match(await reply(/!play <YouTube link or search>/), /!loop <off\|track\|queue>/);
    await command("!whoami");
    assert.match(await reply(/can control playback/), new RegExp(owner.state.snapshot!.account.id));
    await botConnection();
  });

  it("trusted the self-signed certificate on first use and remembered its key", { skip: Boolean(dockerImage) && "data is inside the container" }, async () => {
    const known = JSON.parse(await readFile(join(dataDir, "known-servers.json"), "utf8")) as Record<string, string>;
    assert.deepEqual(Object.values(known), [server.fingerprint]);
    assert.match(botLog, /Trusting the server's self-signed TLS certificate on first use/);
  });

  it("refuses to connect when the server's key differs from the remembered one", { skip: Boolean(dockerImage) && "runs the source" }, async () => {
    const otherData = await mkdtemp(join(tmpdir(), "korero-music-bot-mismatch-"));
    try {
      const host = new URL(server.origin);
      await writeFile(join(otherData, "known-servers.json"), JSON.stringify({ [`${host.hostname}:${host.port}`]: `sha256/${"A".repeat(43)}=` }), { mode: 0o600 });
      const other = spawn(process.execPath, [join(root, "src/index.ts")], { cwd: root, stdio: ["ignore", "pipe", "pipe"],
        env: { ...process.env, KORERO_SERVER_URL: server.origin, BOT_DATA_DIR: otherData, YTDLP_BIN: "true", DENO_BIN: "true" } });
      let log = "";
      for (const stream of [other.stdout!, other.stderr!]) stream.setEncoding("utf8").on("data", (chunk: string) => { log += chunk; });
      const code = await Promise.race([new Promise((done) => other.once("exit", done)), sleep(20_000).then(() => "timeout")]);
      if (code === "timeout") other.kill("SIGKILL");
      assert.equal(code, 1, log.slice(-2000));
      assert.match(log, /changed since the bot first trusted it/);
    } finally {
      await rm(otherData, { recursive: true, force: true });
    }
  });

  it("ignores ordinary chat", async () => {
    await command("just chatting about !play in a sentence");
    await sleep(1000);
    assert.equal(replies.length, 0);
  });

  it("plays a search result into the voice channel", async () => {
    await command("!play a test tone");
    const announced = await reply(/Now playing: Test tone 440 — uploaded by Tone Generator/);
    // The server drops markup that does not show the same words as the text, so this proves the formatting survived.
    const stored = markup.get(announced);
    assert.match(stored?.html ?? "", /<strong>Test tone 440<\/strong>/);
    assert.match(stored?.html ?? "", new RegExp(`<span data-mention="account:${owner.state.snapshot!.account.id}">@Owner</span>`));
    assert.deepEqual(stored?.mentions?.accounts, [owner.state.snapshot!.account.id]);
    const heard = await listen(2);
    assert.ok(heard.seconds > 1.5, `heard ${heard.seconds}s`);
    assert.ok(rms(heard.samples) > 0.02, `too quiet: ${rms(heard.samples)}`);
    assert.equal(dominantFrequency(heard.samples, heard.sampleRate), 440);
  });

  it("queues behind the current track and lists the queue", async () => {
    await command("!play https://youtu.be/tone880AAAA");
    assert.match(await reply(/Queued #1: Test tone 880/), /2:00/);
    await command("!queue");
    const queue = await reply(/^Now: Test tone 440/);
    assert.match(queue, /1\. Test tone 880/);
  });

  it("pauses to silence and resumes", async () => {
    await command("!pause");
    await reply(/^Paused\.$/);
    const paused = await listen(1.5);
    assert.ok(rms(paused.samples) < 0.005, `expected silence while paused, rms ${rms(paused.samples)}`);
    await command("!nowplaying");
    assert.match(await reply(/^⏸️ Paused: Test tone 440/), /volume 50/);
    await command("!resume");
    await reply(/^Resumed\.$/);
    const resumed = await listen(1.5);
    assert.equal(dominantFrequency(resumed.samples, resumed.sampleRate), 440);
  });

  it("changes volume during playback", async () => {
    const before = rms((await listen(1)).samples);
    await command("!volume 15");
    await reply(/Volume set to 15/);
    const after = rms((await listen(1)).samples);
    assert.ok(after < before * 0.3, `volume 15 should be much quieter: ${before} → ${after}`);
    await command("!volume 101");
    await reply(/whole number from 0 to 100/);
    await command("!volume 50");
    await reply(/Volume set to 50/);
  });

  it("skips to the next track", async () => {
    await command("!skip");
    await reply(/Skipped Test tone 440/);
    await reply(/Now playing: Test tone 880/);
    const heard = await listen(1.5);
    assert.equal(dominantFrequency(heard.samples, heard.sampleRate), 880);
  });

  it("rejects bad input, long tracks and unavailable videos", async () => {
    await command("!play https://vimeo.com/123456");
    await reply(/Only YouTube and YouTube Music links are supported/);
    await command("!play https://www.youtube.com/watch?v=longAAAAAAA");
    await reply(/longer than the 2:00:00 limit/);
    await command("!play https://www.youtube.com/watch?v=goneAAAAAAA");
    await reply(/That video is unavailable/);
    await command("!play nothing at all");
    await reply(/No YouTube results/);
  });

  it("queues a bounded playlist and survives an unplayable entry", async () => {
    await command("!play https://www.youtube.com/playlist?list=PLtest");
    await reply(/Queued 3 tracks from the playlist/);
    await command("!queue");
    const queue = await reply(/^Now: /);
    assert.match(queue, /3 queued/);
    await command("!remove 2");
    await reply(/Removed Listed goneAAAAAAA/);
    await command("!clear");
    await reply(/Cleared 2 queued tracks/);
  });

  it("stops publishing while muted by a moderator and resumes after", async () => {
    const connectionId = await botConnection();
    await owner.memberAction({ kind: "moderation.mute", payload: { connectionId, muted: true } });
    await reply(/I can't play audio: a moderator muted me/);
    const producers = await owner.rpc<unknown[]>("media.producers", {});
    assert.equal(producers.length, 0);
    await owner.memberAction({ kind: "moderation.mute", payload: { connectionId, muted: false } });
    await reply(/I can speak again/);
    const heard = await listen(1.5);
    assert.equal(dominantFrequency(heard.samples, heard.sampleRate), 880);
  });

  it("follows a moderator's move, playing and taking commands in the new channel", async () => {
    const connectionId = await botConnection();
    const other = (await owner.createChannel({ name: "Elsewhere" })).id;
    await owner.channel(other).join();
    botChannel = other;
    await owner.memberAction({ kind: "channel.move", payload: { channelId: other, connectionId } });
    await reply(/^I'm now in Elsewhere; the music continues here\.$/);
    const heard = await listen(1.5);
    assert.equal(dominantFrequency(heard.samples, heard.sampleRate), 880);
    await command("!nowplaying");
    assert.match(await reply(/^(▶️ Playing|State|⏸️ Paused)/), /^▶️ Playing: Test tone 880/);
    const producers = await owner.rpc<unknown[]>("media.producers", {});
    assert.equal(producers.length, 1);
    await owner.channel(lobby).join();
    botChannel = lobby;
    // A move keeps the connection, so the ID from before still names the bot.
    await owner.memberAction({ kind: "channel.move", payload: { channelId: lobby, connectionId } });
    await reply(/^I'm now in Lobby/);
  });

  it("refuses control commands from accounts that are not allowed", async () => {
    const guest = new KoreroClient(server.origin, { transport: createTransport({ fingerprint: server.fingerprint }) });
    try {
      await guest.connect({ identity: await generateIdentity(), deviceName: "Guest", action: { operation: "register", displayName: "Guest" } });
      await guest.channel(botChannel).send("!stop");
      await reply(/Sorry Guest, you aren't allowed to control playback/);
      await guest.channel(botChannel).send("!queue");
      await reply(/^Now: Test tone 880/);
    } finally {
      await guest.disconnect();
    }
  });

  it("reconnects after the server restarts, rejoins voice and keeps playing", async () => {
    await command("!play https://youtu.be/tone660AAAA");
    await reply(/Now playing: Test tone 660|Queued/);
    await command("!skip");
    await reply(/Now playing: Test tone 660/);
    const identity = owner.state.snapshot!.account.id;
    await server.restart();
    // The owner's own session also dropped; sign it back in with a fresh client.
    owner = new KoreroClient(server.origin, { transport: createTransport({ fingerprint: server.fingerprint }) });
    await owner.connect({ identity: ownerIdentity, deviceName: "Owner" });
    assert.equal(owner.state.snapshot!.account.id, identity);
    await owner.channel(lobby).join();
    owner.on("messageCreate", onMessage);
    owner.on("messageUpdate", onEdit);
    const deadline = Date.now() + 30_000;
    while (!/Connected to Korero[\s\S]*Connected to Korero/.test(botLog)) {
      if (Date.now() > deadline) throw new Error(`The bot did not reconnect:\n${botLog.slice(-3000)}`);
      await sleep(200);
    }
    const heard = await listen(1.5);
    assert.equal(dominantFrequency(heard.samples, heard.sampleRate), 660);
    const producers = await owner.rpc<unknown[]>("media.producers", {});
    assert.equal(producers.length, 1, "exactly one audio producer after reconnecting");
  });

  it("stops, leaves voice and releases its producer", async () => {
    await command("!stop");
    await reply(/Stopped and cleared the queue/);
    await command("!leave");
    await reply(/Left the voice channel/);
    await sleep(500);
    const diagnostics = await owner.rpc<{ producers: number }>("admin.diagnostics", {});
    assert.equal(diagnostics.producers, 0);
    const state = await owner.rpc<Snapshot>("state.get");
    assert.ok(!state.members.some((member) => member.accountId === botAccountId));
    // It still follows the channel's chat, so it can be called back.
    await command("!join");
    await reply(/^Joined\./);
    await botConnection();
  });

  it("plays a real YouTube search", { skip: !youtube && "set KORERO_LIVE_YOUTUBE=1 with YTDLP_BIN and DENO_BIN" }, async () => {
    await command("!play Kevin MacLeod Monkeys Spinning Monkeys");
    await reply(/Now playing: .*Monkeys/i, 60_000);
    // Real extraction takes a few seconds after the announcement; wait for audio to flow.
    const deadline = Date.now() + 60_000;
    for (;;) {
      await command("!nowplaying");
      if (/^▶️ Playing:/.test(await reply(/^(▶️ Playing|State|⏸️ Paused)/))) break;
      if (Date.now() > deadline) throw new Error("Playback never started");
      await sleep(1000);
    }
    const heard = await listen(3);
    assert.ok(rms(heard.samples) > 0.01, `too quiet: ${rms(heard.samples)}`);
    await command("!stop");
    await reply(/Stopped/);
  });

  it("shuts down cleanly on SIGTERM", async () => {
    bot.kill("SIGTERM");
    const code = await new Promise((done) => bot.once("exit", done));
    assert.equal(code, 0, botLog.slice(-2000));
    assert.doesNotMatch(botLog, /SECRET|sig=|Bearer /);
  });
});
