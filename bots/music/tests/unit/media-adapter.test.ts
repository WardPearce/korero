import assert from "node:assert/strict";
import { describe, it } from "node:test";
import type { Member, SessionMediaAdapter, Snapshot } from "korero-chat";
import { silentLogger } from "../../src/utils/logger.ts";
import { AudioOutput, SendOnlyMediaAdapter, SendOnlyVoice, speakBlock, type VoiceStatus } from "../../src/voice/media-adapter.ts";

// node-webrtc's native finalizers can abort during Node's environment teardown; exit before it runs.
process.once("beforeExit", (code) => process.exit(code));

const channelId = "00000000-0000-4000-8000-000000000001";
const connectionId = "conn-1";
const routerCapabilities = {
  codecs: [{ kind: "audio", mimeType: "audio/opus", clockRate: 48000, channels: 2, preferredPayloadType: 100,
    parameters: { useinbandfec: 1 }, rtcpFeedback: [{ type: "transport-cc" }] }],
  headerExtensions: [],
};

function snapshot(member: Partial<Member> | null, audioBitrate?: number): Snapshot {
  return {
    connectionId, channelId, account: { id: "bot", displayName: "Bot", role: "member" },
    channels: [{ id: channelId, name: "Lobby", description: "", parentId: null, capacity: null, temporary: false, passwordRequired: false, audioBitrate }],
    presence: [], serverPermissions: [], roles: [],
    members: member ? [{ connectionId, accountId: "bot", displayName: "Bot", muted: false, deafened: false, adminMuted: false, ...member }] : [],
  };
}

const tick = (ms = 20) => new Promise((done) => setTimeout(done, ms));

/** A scripted signaling channel: records requests and lets a test hold back replies. */
function signaling() {
  const requests: { type: string; payload: unknown }[] = [];
  const held = new Map<string, (value: unknown) => void>();
  const hold = new Set<string>();
  const request = <T>(type: string, payload: unknown): Promise<T> => {
    requests.push({ type, payload });
    const reply = type === "media.capabilities" ? { ...routerCapabilities, iceServers: [] }
      : type === "media.transport.create" ? { id: "transport-1", iceParameters: { usernameFragment: "u", password: "p", iceLite: true },
        iceCandidates: [], dtlsParameters: { role: "auto", fingerprints: [{ algorithm: "sha-256", value: "AA:".repeat(31) + "AA" }] } }
      : {};
    if (hold.has(type)) return new Promise<T>((resolve) => held.set(type, resolve as (value: unknown) => void)).then(() => reply as T);
    return Promise.resolve(reply as T);
  };
  return { requests, request, hold, release: (type: string) => held.get(type)?.(undefined), types: () => requests.map(({ type }) => type) };
}

describe("speakBlock", () => {
  const cases: [Partial<Member> | null, ReturnType<typeof speakBlock>][] = [
    [{}, null],
    [{ canTalk: true }, null],
    [null, "notMember"],
    [{ muted: true }, "muted"],
    [{ adminMuted: true }, "adminMuted"],
    [{ deafened: true }, "deafened"],
    [{ adminDeafened: true }, "adminDeafened"],
    [{ afk: true, muted: true, deafened: true }, "afk"],
    [{ canTalk: false }, "talkPower"],
  ];
  for (const [member, expected] of cases) {
    it(`${JSON.stringify(member)} → ${expected}`, () => assert.equal(speakBlock(snapshot(member), connectionId), expected));
  }
});

describe("SendOnlyVoice", () => {
  it("does not touch media while the bot may not speak", async () => {
    const { request, types } = signaling();
    const voice = new SendOnlyVoice(channelId, connectionId, request, () => {}, new AudioOutput(), silentLogger);
    voice.update(snapshot({ adminMuted: true }));
    await tick();
    assert.deepEqual(types(), []);
    assert.equal(voice.voice, "muted");
    assert.equal(voice.status.blocked, "adminMuted");
    voice.update(snapshot({ adminDeafened: true }));
    assert.equal(voice.voice, "deafened");
    voice.close();
  });

  it("asks for video capabilities so the reply includes ICE servers", async () => {
    const { request, requests, hold } = signaling();
    hold.add("media.transport.create");
    const voice = new SendOnlyVoice(channelId, connectionId, request, () => {}, new AudioOutput(), silentLogger);
    voice.update(snapshot({}));
    await tick(200);
    assert.deepEqual(requests[0], { type: "media.capabilities", payload: { kind: "video" } });
    assert.deepEqual(requests[1], { type: "media.transport.create", payload: { direction: "send" } });
    voice.close();
  });

  it("closes a transport whose creation finished after the bot left", async () => {
    const { request, hold, release, types, requests } = signaling();
    hold.add("media.transport.create");
    const voice = new SendOnlyVoice(channelId, connectionId, request, () => {}, new AudioOutput(), silentLogger);
    voice.update(snapshot({}));
    await tick(200);
    assert.equal(types().at(-1), "media.transport.create");
    voice.close();
    release("media.transport.create");
    await tick(100);
    assert.deepEqual(requests.at(-1), { type: "media.transport.close", payload: { transportId: "transport-1" } });
    assert.ok(!types().includes("media.producer.create"));
  });

  it("closes a late transport when the bot is muted mid-setup, without retrying", async () => {
    const { request, hold, release, types } = signaling();
    hold.add("media.transport.create");
    const voice = new SendOnlyVoice(channelId, connectionId, request, () => {}, new AudioOutput(), silentLogger, { initialMs: 10, maxMs: 10 });
    voice.update(snapshot({}));
    await tick(200);
    voice.update(snapshot({ muted: true }));
    release("media.transport.create");
    await tick(100);
    assert.equal(types().filter((type) => type === "media.transport.create").length, 1);
    assert.ok(types().includes("media.transport.close"));
    voice.close();
  });

  it("starts over after a media reset", async () => {
    const { request, hold, release, types } = signaling();
    hold.add("media.transport.create");
    const voice = new SendOnlyVoice(channelId, connectionId, request, () => {}, new AudioOutput(), silentLogger);
    voice.update(snapshot({}));
    await tick(200);
    voice.event("media.reset", { channelId, reason: "worker" });
    // Attempts run one after another; the stale one finishes (and closes its transport) before the new one starts.
    release("media.transport.create");
    await tick(200);
    assert.ok(types().includes("media.transport.close"));
    assert.equal(types().filter((type) => type === "media.capabilities").length, 2, "device state is discarded");
    voice.event("media.reset", { channelId: "another-channel" });
    await tick(50);
    assert.equal(types().filter((type) => type === "media.capabilities").length, 2, "other channels' resets are ignored");
    voice.close();
  });
});

describe("SendOnlyMediaAdapter", () => {
  it("never publishes in a channel it is not allowed to use", async () => {
    const adapter = new SendOnlyMediaAdapter(new AudioOutput(), silentLogger, { allowChannel: (id) => id === "somewhere-else" });
    const { request, types } = signaling();
    const session = (adapter as SessionMediaAdapter).open(channelId, connectionId, request, () => {}, {}) as SendOnlyVoice;
    session.update(snapshot({}));
    await tick(50);
    assert.deepEqual(types(), []);
    assert.equal(session.status.blocked, "otherChannel");
    session.close();
  });

  it("reports status for the open session and clears it on stop", () => {
    const statuses: VoiceStatus[] = [];
    const adapter = new SendOnlyMediaAdapter(new AudioOutput(), silentLogger, { status: (status) => statuses.push(status) });
    const { request } = signaling();
    const session = (adapter as SessionMediaAdapter).open(channelId, connectionId, request, () => {}, {}) as SendOnlyVoice;
    session.update(snapshot({ adminMuted: true }));
    assert.equal(statuses.at(-1)?.blocked, "adminMuted");
    session.close();
    adapter.stop();
    assert.deepEqual(statuses.at(-1), { channelId: null, publishing: false, blocked: null, error: null });
  });
});
