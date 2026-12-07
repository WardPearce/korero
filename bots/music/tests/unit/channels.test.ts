import assert from "node:assert/strict";
import { describe, it } from "node:test";
import type { Snapshot } from "korero-chat";
import { channelCandidates } from "../../src/bot/client.ts";

const channel = (id: string, passwordRequired = false) => ({ id, name: id, description: "", parentId: null, capacity: null,
  temporary: false, passwordRequired });
const snapshot = (channels: ReturnType<typeof channel>[]) => ({ channels } as unknown as Snapshot);
const ids = (list: { id: string }[]) => list.map(({ id }) => id);

describe("channelCandidates", () => {
  const server = snapshot([channel("lobby"), channel("secret", true), channel("music"), channel("afk")]);

  it("tries channels in the server's order, skipping password-protected ones", () => {
    assert.deepEqual(ids(channelCandidates(server)), ["lobby", "music", "afk"]);
  });

  it("puts the preferred channel first", () => {
    assert.deepEqual(ids(channelCandidates(server, "music")), ["music", "lobby", "afk"]);
  });

  it("includes a protected preferred channel only when its password is known", () => {
    assert.deepEqual(ids(channelCandidates(server, "secret")), ["lobby", "music", "afk"]);
    assert.deepEqual(ids(channelCandidates(server, "secret", "pw")), ["secret", "lobby", "music", "afk"]);
  });

  it("falls back to the others when the preferred channel no longer exists", () => {
    assert.deepEqual(ids(channelCandidates(server, "deleted")), ["lobby", "music", "afk"]);
  });

  it("returns nothing when no channel can be joined", () => {
    assert.deepEqual(channelCandidates(snapshot([channel("secret", true)])), []);
  });
});
