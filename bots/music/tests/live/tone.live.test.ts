/**
 * Opt-in: publishes a synthetic tone through a real Korero server and checks that another client decodes it.
 *
 *   KORERO_LIVE_TEST=1 npm run test:live
 *
 * It starts this repository's backend with Bun on random local ports, so it needs Bun and the backend's dependencies.
 */
import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { generateIdentity, KoreroClient, type Snapshot } from "korero-chat";
import { createTransport } from "../../src/bot/transport.ts";
import { FramePump } from "../../src/voice/audio-source.ts";
import { AudioOutput, SendOnlyMediaAdapter, type VoiceStatus } from "../../src/voice/media-adapter.ts";
import { toneFrames } from "../../src/voice/pcm.ts";
import { createLogger } from "../../src/utils/logger.ts";
import { dominantFrequency, Listener, rms } from "./receiver.ts";
import { startLocalServer, type LocalServer } from "./server.ts";

const enabled = process.env.KORERO_LIVE_TEST === "1";
// node-webrtc's native finalizers can abort during Node's environment teardown; exit before it runs.
process.once("beforeExit", (code) => process.exit(code));
const sleep = (ms: number) => new Promise((done) => setTimeout(done, ms));

async function until<T>(read: () => T, accept: (value: T) => boolean, ms = 10_000) {
  const deadline = Date.now() + ms;
  for (;;) {
    const value = read();
    if (accept(value)) return value;
    if (Date.now() > deadline) throw new Error(`Timed out; last value ${JSON.stringify(value)}`);
    await sleep(50);
  }
}

describe("live Korero voice", { skip: !enabled && "set KORERO_LIVE_TEST=1" }, () => {
  let server: LocalServer;
  let bot: KoreroClient;
  let owner: KoreroClient;
  let adapter: SendOnlyMediaAdapter;
  let pump: FramePump;
  let lobby: string;
  let statuses: VoiceStatus[] = [];
  const logger = createLogger({ level: process.env.LOG_LEVEL === "debug" ? "debug" : "warn" }, "live");

  before(async () => {
    server = await startLocalServer();
    const transport = createTransport({ fingerprint: server.fingerprint });
    owner = new KoreroClient(server.origin, { transport });
    await owner.connect({ identity: await generateIdentity(), deviceName: "Listener",
      action: { operation: "bootstrap", displayName: "Listener", token: server.setupToken } });
    const output = new AudioOutput();
    adapter = new SendOnlyMediaAdapter(output, logger, { status: (status) => statuses.push(status) }, { initialMs: 200, maxMs: 1000 });
    bot = new KoreroClient(server.origin, { transport, media: adapter });
    await bot.connect({ identity: await generateIdentity(), deviceName: "Music bot test",
      action: { operation: "register", displayName: "Music Bot" } });
    lobby = (owner.state.snapshot as Snapshot).channels.find(({ name }) => name === "Lobby")!.id;
    pump = new FramePump(output, { volume: 100 });
    const tone = toneFrames(440, 0.5);
    const feed = () => {
      while (pump.write(Buffer.from(tone().buffer))) { /* fill until the pump asks us to wait */ }
    };
    pump.on("drain", feed);
    feed();
    pump.start();
  });

  after(async () => {
    pump?.stop();
    await bot?.disconnect().catch(() => {});
    await owner?.disconnect().catch(() => {});
    await server?.stop();
  });

  it("publishes a tone that another member hears at 440 Hz", async () => {
    await owner.channel(lobby).join();
    await bot.channel(lobby).join();
    await until(() => adapter.status, (status) => status.publishing);
    const listener = new Listener(owner);
    try {
      await listener.start(bot.connectionId!);
      await sleep(1500);
      listener.reset();
      await sleep(2000);
      const { samples, sampleRate, seconds } = listener.heard();
      assert.ok(seconds > 1.5, `heard only ${seconds}s of audio`);
      assert.ok(rms(samples) > 0.05, `audio too quiet: rms ${rms(samples)}`);
      assert.equal(dominantFrequency(samples, sampleRate), 440);
    } finally {
      listener.close();
    }
  });

  it("applies software volume without republishing", async () => {
    const listener = new Listener(owner);
    try {
      const producer = await listener.start(bot.connectionId!);
      await sleep(1000);
      listener.reset();
      await sleep(1000);
      const loud = rms(listener.heard().samples);
      pump.setVolume(30);
      await sleep(600);
      listener.reset();
      await sleep(1000);
      const quiet = rms(listener.heard().samples);
      pump.setVolume(100);
      assert.ok(quiet < loud * 0.25, `volume 30 should be much quieter (loud ${loud}, quiet ${quiet})`);
      assert.equal(adapter.current?.status.publishing, true);
      const producers = await owner.rpc<{ producerId: string }[]>("media.producers", {});
      assert.deepEqual(producers.map(({ producerId }) => producerId), [producer]);
    } finally {
      listener.close();
    }
  });

  it("stops publishing when a moderator mutes the bot and resumes when unmuted", async () => {
    statuses = [];
    await owner.memberAction({ kind: "moderation.mute", payload: { connectionId: bot.connectionId!, muted: true } });
    await until(() => adapter.status, (status) => status.blocked === "adminMuted" && !status.publishing);
    const during = await owner.rpc<unknown[]>("media.producers", {});
    assert.equal(during.length, 0);
    await owner.memberAction({ kind: "moderation.mute", payload: { connectionId: bot.connectionId!, muted: false } });
    await until(() => adapter.status, (status) => status.blocked === null && status.publishing);
    const listener = new Listener(owner);
    try {
      await listener.start(bot.connectionId!);
      await sleep(1500);
      listener.reset();
      await sleep(1000);
      const { samples, sampleRate } = listener.heard();
      assert.equal(dominantFrequency(samples, sampleRate), 440);
    } finally {
      listener.close();
    }
  });

  it("releases its transport and producer when it leaves the channel", async () => {
    await bot.channel(lobby).join().catch(() => {});
    await bot.leaveChannel();
    await until(() => adapter.status, (status) => status.channelId === null);
    await sleep(300);
    const diagnostics = await owner.rpc<{ producers: number; transports?: number }>("admin.diagnostics", {});
    assert.equal(diagnostics.producers, 0);
  });
});
