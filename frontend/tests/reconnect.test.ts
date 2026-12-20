import { expect, test } from "bun:test";
import { NeedsAttentionError, rejoinTarget, ServerReconnects, type Rejoin } from "../src/lib/connection/reconnect";
import { offline, type VoiceState } from "korero-chat/source";

const delays = { first: 5, max: 20 };
const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

function inVoice(member: Record<string, unknown>): VoiceState {
  return { ...offline, phase: "online", snapshot: {
    connectionId: "me", channelId: "lounge",
    members: [{ connectionId: "other", muted: true }, { connectionId: "me", ...member }],
  } } as unknown as VoiceState;
}

test("rejoinTarget keeps the channel and the person's own mute and deafen", () => {
  expect(rejoinTarget(inVoice({ muted: true, deafened: false }))).toEqual({ channelId: "lounge", muted: true, deafened: false, afk: false });
  expect(rejoinTarget(inVoice({ muted: true, deafened: true, afk: true }))).toEqual({ channelId: "lounge", muted: false, deafened: false, afk: true });
  expect(rejoinTarget(offline)).toBeNull();
  expect(rejoinTarget({ ...inVoice({}), snapshot: { ...inVoice({}).snapshot!, channelId: null } })).toBeNull();
});

test("retries with growing delays until an attempt succeeds", async () => {
  const calls: (Rejoin | null)[] = [];
  const reconnects = new ServerReconnects(async (_origin, rejoin) => {
    calls.push(rejoin);
    if (calls.length < 3) throw new Error("offline");
  }, () => { throw new Error("must not give up"); }, delays);
  const rejoin = { channelId: "lounge", muted: false, deafened: false, afk: false };
  reconnects.start("https://a", rejoin);
  expect(reconnects.has("https://a")).toBe(true);
  await wait(80);
  expect(calls).toEqual([rejoin, rejoin, rejoin]);
  expect(reconnects.has("https://a")).toBe(false);
});

test("stops and reports a failure that needs the person", async () => {
  let attempts = 0;
  const failures: unknown[] = [];
  const reconnects = new ServerReconnects(async () => {
    attempts += 1;
    throw new NeedsAttentionError("Enter the server password");
  }, (_origin, error) => failures.push(error), delays);
  reconnects.start("https://a", null);
  await wait(60);
  expect(attempts).toBe(1);
  expect(failures).toHaveLength(1);
  expect(reconnects.has("https://a")).toBe(false);
});

test("cancel stops further attempts", async () => {
  let attempts = 0;
  const reconnects = new ServerReconnects(async () => { attempts += 1; throw new Error("offline"); }, () => {}, delays);
  reconnects.start("https://a", null);
  await wait(8);
  reconnects.cancel("https://a");
  const seen = attempts;
  await wait(60);
  expect(attempts).toBe(seen);
  expect(reconnects.has("https://a")).toBe(false);
});

test("a second drop keeps the channel from the first", async () => {
  const calls: (Rejoin | null)[] = [];
  const reconnects = new ServerReconnects(async (_origin, rejoin) => { calls.push(rejoin); }, () => {}, delays);
  const rejoin = { channelId: "lounge", muted: true, deafened: false, afk: false };
  reconnects.start("https://a", rejoin);
  reconnects.start("https://a", null);
  await wait(20);
  expect(calls).toEqual([rejoin]);
});

test("retryNow skips the wait", async () => {
  let attempts = 0;
  const reconnects = new ServerReconnects(async () => { attempts += 1; }, () => {}, { first: 10_000, max: 10_000 });
  reconnects.start("https://a", null);
  reconnects.retryNow();
  await wait(5);
  expect(attempts).toBe(1);
  expect(reconnects.has("https://a")).toBe(false);
});
