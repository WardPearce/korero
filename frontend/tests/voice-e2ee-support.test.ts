import { afterEach, describe, expect, test } from "bun:test";
import { createVoiceKeyPins, type PinStore } from "../src/lib/media/e2ee/channel-encryption";
import { voiceE2eeSupport } from "../src/lib/media/e2ee/support";
import { sendVideoCodec } from "../src/lib/media/screen-share-settings";

const scope = globalThis as Record<string, unknown>;
const originalSender = scope.RTCRtpSender;
const originalScript = scope.RTCRtpScriptTransform;

afterEach(() => {
  scope.RTCRtpSender = originalSender;
  scope.RTCRtpScriptTransform = originalScript;
});

describe("voice E2EE support", () => {
  test("support prefers script transforms", () => {
    scope.RTCRtpScriptTransform = class {};
    scope.RTCRtpSender = class { createEncodedStreams() {} };
    expect(voiceE2eeSupport()).toBe("script");
    delete scope.RTCRtpScriptTransform;
    expect(voiceE2eeSupport()).toBe("streams");
    scope.RTCRtpSender = class {};
    expect(voiceE2eeSupport()).toBeNull();
    delete scope.RTCRtpSender;
    expect(voiceE2eeSupport()).toBeNull();
  });

  test("e2ee screen shares use VP8 even when H.264 is preferred", () => {
    const vp8 = { kind: "video" as const, mimeType: "video/VP8", clockRate: 90000 };
    const h264 = { kind: "video" as const, mimeType: "video/H264", clockRate: 90000 };
    expect(sendVideoCodec([h264, vp8], "h264", true)).toBe(vp8);
    expect(sendVideoCodec([h264, vp8], "h264", false)).toBe(h264);
    expect(sendVideoCodec([h264], "h264", true)).toBeUndefined();
  });
});

describe("voice key pins", () => {
  function memoryStore() {
    const items = new Map<string, unknown>();
    const store: PinStore = {
      get: async (key) => (items.has(key) ? { key, value: items.get(key) } : undefined),
      put: async ({ key, value }) => { items.set(key, value); },
    };
    return { items, store };
  }

  test("pin an account's key on first sight and report later changes", async () => {
    const { items, store } = memoryStore();
    const pins = createVoiceKeyPins(store, "server", "me", { publicKey: "own" });
    expect(await pins.check("alice", "key-1")).toBe("new");
    expect([...items]).toEqual([[`voice-identity-pin:${JSON.stringify(["server", "own", "alice"])}`, "key-1"]]);
    expect(await pins.check("alice", "key-1")).toBe("known");
    expect(await pins.check("alice", "key-2")).toBe("changed");
    await pins.trust("alice", "key-2");
    expect(await pins.check("alice", "key-2")).toBe("known");
    expect(await pins.check("alice", "key-1")).toBe("changed");
  });

  test("keep pins separate per server and signed-in identity", async () => {
    const { store } = memoryStore();
    expect(await createVoiceKeyPins(store, "server", "me", { publicKey: "own" }).check("alice", "key-1")).toBe("new");
    expect(await createVoiceKeyPins(store, "other", "me", { publicKey: "own" }).check("alice", "key-2")).toBe("new");
    expect(await createVoiceKeyPins(store, "server", "me", { publicKey: "second" }).check("alice", "key-2")).toBe("new");
    expect(await createVoiceKeyPins(store, "server", "me", { publicKey: "own" }).check("alice", "key-2")).toBe("changed");
  });
});
