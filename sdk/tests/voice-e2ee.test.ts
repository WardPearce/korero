import { expect, test } from "bun:test";
import { encodeBase64Url, frameCipher, frameGeneration, generateIdentity, generateSenderKey, ratchetSenderKey, unwrapSenderKey, wrapSenderKey } from "../src";

const counter = (sealed: Uint8Array) => new DataView(sealed.buffer, sealed.byteOffset + sealed.length - 13, 8).getBigUint64(0);
const bytes = (length: number, start = 0) => Uint8Array.from({ length }, (_, index) => (start + index) & 0xff);

test("audio frame round-trips and keeps the Opus TOC byte clear", async () => {
  const key = generateSenderKey(0);
  const tx = await frameCipher("c", "s", key), rx = await frameCipher("c", "s", key);
  const frame = Uint8Array.of(0xfc, 1, 2, 3, 4);
  const sealed = await tx.encrypt(frame, "audio");
  expect(sealed[0]).toBe(0xfc);
  expect(sealed.length).toBe(frame.length + 16 + 13);
  expect(sealed.at(-1)).toBe(1);
  expect(frameGeneration(sealed)).toBe(0);
  expect(await rx.decrypt(sealed, "audio")).toEqual(frame);
});

test("VP8 key frames keep 10 clear bytes and delta frames keep 3", async () => {
  const key = generateSenderKey(7);
  const tx = await frameCipher("c", "s", key), rx = await frameCipher("c", "s", key);
  const frame = bytes(40, 100);
  const keyFrame = await tx.encrypt(frame, "videoKey");
  expect(keyFrame.subarray(0, 10)).toEqual(frame.subarray(0, 10));
  expect(keyFrame[10]).not.toBe(frame[10]);
  expect(frameGeneration(keyFrame)).toBe(7);
  expect(await rx.decrypt(keyFrame, "videoKey")).toEqual(frame);
  const delta = await tx.encrypt(frame, "videoDelta");
  expect(delta.subarray(0, 3)).toEqual(frame.subarray(0, 3));
  expect(await rx.decrypt(delta, "videoDelta")).toEqual(frame);
  // The clear header length is part of the frame's meaning, so the wrong kind does not decrypt.
  await expect(rx.decrypt(delta, "videoKey")).rejects.toThrow();
});

test("two frames never share an IV", async () => {
  const tx = await frameCipher("c", "s", generateSenderKey(0));
  const frame = bytes(20);
  const first = await tx.encrypt(frame, "audio"), second = await tx.encrypt(frame, "audio");
  expect(counter(first) < 2n ** 63n).toBe(true);
  expect(counter(second)).toBe(counter(first) + 1n);
  expect(first.subarray(1, -13)).not.toEqual(second.subarray(1, -13));
});

test("separate ciphers for one key start at different counters", async () => {
  const key = generateSenderKey(0);
  const frame = bytes(20);
  const first = await (await frameCipher("c", "s", key)).encrypt(frame, "audio");
  const second = await (await frameCipher("c", "s", key)).encrypt(frame, "audio");
  expect(first.subarray(-13, -5)).not.toEqual(second.subarray(-13, -5));
  expect(first.subarray(1, -13)).not.toEqual(second.subarray(1, -13));
});

test("a separately built receiver decrypts frames well past the starting counter", async () => {
  const key = generateSenderKey(2);
  const tx = await frameCipher("c", "s", key), rx = await frameCipher("c", "s", key);
  let sealed = new Uint8Array();
  for (let index = 0; index < 100; index++) sealed = await tx.encrypt(bytes(12, index), "audio");
  const firstCounter = counter(await (await frameCipher("c", "s", key)).encrypt(bytes(12), "audio"));
  expect(firstCounter).not.toBe(counter(sealed));
  expect(await rx.decrypt(sealed, "audio")).toEqual(bytes(12, 99));
});

test("tampering with clear header or trailer fails decryption", async () => {
  const key = generateSenderKey(0);
  const tx = await frameCipher("c", "s", key), rx = await frameCipher("c", "s", key);
  const sealed = await tx.encrypt(bytes(30), "videoDelta");
  for (const index of [0, 2, sealed.length - 13, sealed.length - 6, 5]) {
    const changed = sealed.slice();
    changed[index]! ^= 1;
    await expect(rx.decrypt(changed, "videoDelta")).rejects.toThrow();
  }
  await expect(rx.decrypt(sealed.subarray(0, 3 + 16 + 12), "videoDelta")).rejects.toThrow();
  await expect(rx.decrypt(new Uint8Array(0), "audio")).rejects.toThrow();
  expect(await rx.decrypt(sealed, "videoDelta")).toEqual(bytes(30));
});

test("a frame from another channel, sender or generation does not decrypt", async () => {
  const key = generateSenderKey(0);
  const sealed = await (await frameCipher("c", "s", key)).encrypt(bytes(10), "audio");
  await expect((await frameCipher("c2", "s", key)).decrypt(sealed, "audio")).rejects.toThrow();
  await expect((await frameCipher("c", "s2", key)).decrypt(sealed, "audio")).rejects.toThrow();
  await expect((await frameCipher("c", "s", generateSenderKey(0))).decrypt(sealed, "audio")).rejects.toThrow();
  await expect((await frameCipher("c", "s", { key: key.key, generation: 1 })).decrypt(sealed, "audio")).rejects.toThrow();
});

test("ratchet is deterministic and moves forward", async () => {
  const key = generateSenderKey(3);
  const first = await ratchetSenderKey(key), second = await ratchetSenderKey(key);
  expect(first.generation).toBe(4);
  expect(first.key).toEqual(second.key);
  expect(first.key.length).toBe(16);
  expect(first.key).not.toEqual(key.key);
  expect((await ratchetSenderKey(first)).key).not.toEqual(first.key);
  await expect(ratchetSenderKey(generateSenderKey(0xffffffff))).rejects.toThrow();
});

test("sender keys are 16 random bytes with a uint32 generation", () => {
  const key = generateSenderKey(0);
  expect(key.key.length).toBe(16);
  expect(generateSenderKey(0).key).not.toEqual(key.key);
  for (const generation of [-1, 1.5, 2 ** 32, Number.NaN]) expect(() => generateSenderKey(generation)).toThrow();
});

const context = { serverId: "server", channelId: "channel", senderConnectionId: "alice-conn", recipientConnectionId: "bob-conn" };

test("wrap and unwrap between two identities", async () => {
  const alice = await generateIdentity(), bob = await generateIdentity();
  const key = generateSenderKey(5);
  const message = await wrapSenderKey(context, alice, bob.publicKey, key);
  expect(message.generation).toBe(5);
  expect(message.ciphertext).toMatch(/^[A-Za-z0-9_-]{59}$/);
  expect(message.signature).toMatch(/^[A-Za-z0-9_-]{86}$/);
  const unwrapped = await unwrapSenderKey(context, bob, alice.publicKey, message);
  expect(unwrapped.generation).toBe(5);
  expect(unwrapped.key).toEqual(key.key);
});

test("two devices of one account can exchange keys", async () => {
  const alice = await generateIdentity();
  const key = generateSenderKey(0);
  const message = await wrapSenderKey(context, alice, alice.publicKey, key);
  expect((await unwrapSenderKey(context, alice, alice.publicKey, message)).key).toEqual(key.key);
});

test("unwrap rejects a forged signature, a swapped recipient and a changed generation", async () => {
  const alice = await generateIdentity(), bob = await generateIdentity(), mallory = await generateIdentity();
  const key = generateSenderKey(5);
  const message = await wrapSenderKey(context, alice, bob.publicKey, key);
  const forged = await wrapSenderKey(context, mallory, bob.publicKey, key);
  await expect(unwrapSenderKey(context, bob, alice.publicKey, forged)).rejects.toThrow();
  await expect(unwrapSenderKey(context, bob, alice.publicKey, { ...message, signature: forged.signature })).rejects.toThrow();
  await expect(unwrapSenderKey({ ...context, recipientConnectionId: "carol-conn" }, bob, alice.publicKey, message)).rejects.toThrow();
  await expect(unwrapSenderKey(context, mallory, alice.publicKey, message)).rejects.toThrow();
  await expect(unwrapSenderKey(context, bob, alice.publicKey, { ...message, generation: 6 })).rejects.toThrow();
  for (const alternate of [{ serverId: "s2" }, { channelId: "c2" }, { senderConnectionId: "x" }]) {
    await expect(unwrapSenderKey({ ...context, ...alternate }, bob, alice.publicKey, message)).rejects.toThrow();
  }
  await expect(unwrapSenderKey(context, bob, alice.publicKey, { ...message, ciphertext: message.ciphertext.slice(0, -1) })).rejects.toThrow();
  await expect(unwrapSenderKey(context, bob, encodeBase64Url(new Uint8Array(32)), message)).rejects.toThrow();
});

test("frameGeneration returns null for short or unknown-version frames", async () => {
  expect(frameGeneration(new Uint8Array(5))).toBeNull();
  const sealed = await (await frameCipher("c", "s", generateSenderKey(9))).encrypt(bytes(4), "audio");
  expect(frameGeneration(sealed)).toBe(9);
  const unknown = sealed.slice();
  unknown[unknown.length - 1] = 2;
  expect(frameGeneration(unknown)).toBeNull();
  expect(frameGeneration(sealed.subarray(0, 28))).toBeNull();
});
