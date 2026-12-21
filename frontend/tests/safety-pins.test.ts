import { expect, test } from "bun:test";
import { directConversation, generateIdentity } from "korero-chat/source";
import { safetyCodeFor, safetyPinKey } from "../src/lib/chat/safety-pins";
import { createVoiceKeyPins } from "../src/lib/media/e2ee/channel-encryption";

test("safety pin keys use the existing DM format", () => {
  expect(safetyPinKey("server", "public-key", "alice", "bob")).toBe(
    'direct-safety-code:["server","public-key","alice","bob"]',
  );
});

test("voice members compare the same code as a direct conversation", async () => {
  const alice = await generateIdentity();
  const bob = await generateIdentity();
  const peer = { accountId: "bob", publicKey: bob.publicKey, displayName: "Bob" };
  const dm = await directConversation("server", "alice", alice, peer);
  expect(await safetyCodeFor("server", "alice", alice, peer)).toBe(dm.safetyCode);
  expect(await safetyCodeFor("server", "bob", bob, { accountId: "alice", publicKey: alice.publicKey })).toBe(dm.safetyCode);
});

test("the verified pin takes precedence and explicit trust clears only a mismatched pin", async () => {
  const alice = await generateIdentity();
  const bob = await generateIdentity();
  const nextBob = await generateIdentity();
  const bobCode = await safetyCodeFor("server", "alice", alice, { accountId: "bob", publicKey: bob.publicKey });
  const dmKey = safetyPinKey("server", alice.publicKey, "alice", "bob");
  const voiceKey = `voice-identity-pin:${JSON.stringify(["server", alice.publicKey, "bob"])}`;
  const records = new Map([[dmKey, bobCode], [voiceKey, nextBob.publicKey]]);
  const pins = createVoiceKeyPins({
    get: async (key) => records.has(key) ? { key, value: records.get(key) } : undefined,
    put: async ({ key, value }) => { records.set(key, String(value)); },
    delete: async (key) => { records.delete(key); },
  }, "server", "alice", alice);
  expect(await pins.check("bob", bob.publicKey)).toBe("known");
  expect(await pins.check("bob", nextBob.publicKey)).toBe("changed");

  await pins.trust("bob", bob.publicKey);
  expect(records.get(dmKey)).toBe(bobCode);
  expect(records.get(voiceKey)).toBe(bob.publicKey);

  await pins.trust("bob", nextBob.publicKey);
  expect(records.has(dmKey)).toBe(false);
  expect(records.get(voiceKey)).toBe(nextBob.publicKey);
  expect(await pins.check("bob", nextBob.publicKey)).toBe("known");
  expect(await pins.check("alice", alice.publicKey)).toBe("known");
  expect(await pins.check("alice", nextBob.publicKey)).toBe("changed");
});
