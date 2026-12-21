import { ed25519, x25519 } from "@noble/curves/ed25519.js";
import { publicKey } from "./direct-crypto.js";
import { decodeBase64Url, encodeBase64Url, identitySeed } from "./identity.js";
import type { DeviceIdentity } from "./identity.js";

/** How a media frame is laid out, which decides how many leading bytes stay clear for the SFU and decoders. */
export type FrameKind = "audio" | "videoKey" | "videoDelta";
/** A participant's 16-byte frame encryption key and its uint32 generation. */
export type SenderKey = { key: Uint8Array; generation: number };
/** Encrypts and decrypts frames for one sender under one generation. Decryption throws on any failure. */
export type FrameCipher = {
  generation: number;
  encrypt(frame: Uint8Array, kind: FrameKind): Promise<Uint8Array>;
  decrypt(frame: Uint8Array, kind: FrameKind): Promise<Uint8Array>;
};
/** Who a wrapped sender key travels between: one voice connection to another in one channel. */
export type VoiceKeyContext = { serverId: string; channelId: string; senderConnectionId: string; recipientConnectionId: string };
export type WrappedSenderKey = { generation: number; ciphertext: string; signature: string };

const encoder = new TextEncoder();
const transcript = (fields: unknown[]) => encoder.encode(JSON.stringify(fields));
const clearHeader: Record<FrameKind, number> = { audio: 1, videoKey: 10, videoDelta: 3 };
const version = 0x01;
const trailerLength = 13;
const tagLength = 16;
const maxCounter = 2n ** 64n - 1n;
const salt = new Uint8Array(32);

function checkGeneration(generation: number) {
  if (!Number.isInteger(generation) || generation < 0 || generation > 0xffffffff) throw new Error("Invalid key generation.");
}

function checkKey(key: SenderKey) {
  checkGeneration(key.generation);
  if (key.key.length !== 16) throw new Error("Invalid sender key.");
}

async function hkdfBits(key: Uint8Array, info: unknown[], bits: number) {
  const raw = new Uint8Array(key);
  const material = await crypto.subtle.importKey("raw", raw, "HKDF", false, ["deriveBits"]);
  raw.fill(0);
  return new Uint8Array(await crypto.subtle.deriveBits({ name: "HKDF", hash: "SHA-256", salt, info: transcript(info) }, material, bits));
}

export function generateSenderKey(generation: number): SenderKey {
  checkGeneration(generation);
  return { key: crypto.getRandomValues(new Uint8Array(16)), generation };
}

/** The key a sender moves to when someone joins. Anyone holding `key` can derive it, so it never reveals `key`. */
export async function ratchetSenderKey(key: SenderKey): Promise<SenderKey> {
  checkKey(key);
  checkGeneration(key.generation + 1);
  return { key: await hkdfBits(key.key, ["korero-voice-ratchet-v1"], 128), generation: key.generation + 1 };
}

/** The generation in a sealed frame's trailer, or null if it isn't a version 1 frame. */
export function frameGeneration(frame: Uint8Array): number | null {
  if (frame.length < trailerLength + tagLength || frame[frame.length - 1] !== version) return null;
  return new DataView(frame.buffer, frame.byteOffset + frame.length - 5, 4).getUint32(0);
}

/**
 * Builds the cipher for one sender key. Its encrypt counter starts at a random value below 2^63, so separate
 * instances for the same key don't realistically reuse an IV; callers should still share one encrypting instance per key.
 */
export async function frameCipher(channelId: string, senderConnectionId: string, key: SenderKey): Promise<FrameCipher> {
  checkKey(key);
  const { generation } = key;
  const derived = await hkdfBits(key.key, ["korero-voice-frame-v1", channelId, senderConnectionId, generation], 224);
  const aes = await crypto.subtle.importKey("raw", derived.subarray(0, 16), "AES-GCM", false, ["encrypt", "decrypt"]);
  const ivSalt = derived.slice(16);
  derived.fill(0);
  const start = crypto.getRandomValues(new Uint8Array(8));
  start[0]! &= 0x7f;
  let next = new DataView(start.buffer).getBigUint64(0);

  const iv = (counter: bigint) => {
    const value = new Uint8Array(12);
    new DataView(value.buffer).setBigUint64(4, counter);
    for (let index = 0; index < 12; index++) value[index]! ^= ivSalt[index]!;
    return value;
  };

  return {
    generation,
    /** Seals a frame under the next counter value, which starts at a random point below 2^63. */
    async encrypt(frame, kind) {
      const header = clearHeader[kind];
      if (frame.length < header) throw new Error("The frame is too short to encrypt.");
      if (next > maxCounter) throw new Error("The frame counter is exhausted.");
      const counter = next++;
      const trailer = new Uint8Array(trailerLength);
      const view = new DataView(trailer.buffer);
      view.setBigUint64(0, counter);
      view.setUint32(8, generation);
      trailer[12] = version;
      const additionalData = new Uint8Array(header + trailerLength);
      additionalData.set(frame.subarray(0, header));
      additionalData.set(trailer, header);
      const ciphertext = new Uint8Array(await crypto.subtle.encrypt({ name: "AES-GCM", iv: iv(counter), additionalData }, aes,
        frame.slice(header)));
      const sealed = new Uint8Array(header + ciphertext.length + trailerLength);
      sealed.set(frame.subarray(0, header));
      sealed.set(ciphertext, header);
      sealed.set(trailer, header + ciphertext.length);
      return sealed;
    },
    async decrypt(frame, kind) {
      const header = clearHeader[kind];
      if (frame.length < header + tagLength + trailerLength) throw new Error("The frame is too short to decrypt.");
      if (frameGeneration(frame) !== generation) throw new Error("The frame is for a different key.");
      const trailerStart = frame.length - trailerLength;
      const counter = new DataView(frame.buffer, frame.byteOffset + trailerStart, 8).getBigUint64(0);
      const additionalData = new Uint8Array(header + trailerLength);
      additionalData.set(frame.subarray(0, header));
      additionalData.set(frame.subarray(trailerStart), header);
      const plaintext = new Uint8Array(await crypto.subtle.decrypt({ name: "AES-GCM", iv: iv(counter), additionalData }, aes,
        frame.slice(header, trailerStart)));
      const opened = new Uint8Array(header + plaintext.length);
      opened.set(frame.subarray(0, header));
      opened.set(plaintext, header);
      return opened;
    },
  };
}

const keyInfo = (context: VoiceKeyContext, generation: number) => ["korero-voice-key-v1", context.serverId, context.channelId,
  context.senderConnectionId, context.recipientConnectionId, generation];

async function wrapKey(identity: DeviceIdentity, peerPublicKey: string, info: Uint8Array<ArrayBuffer>) {
  const seed = identitySeed(identity.privateKey);
  try {
    if (encodeBase64Url(ed25519.getPublicKey(seed)) !== identity.publicKey) throw new Error("Invalid voice identity.");
    const montgomery = ed25519.utils.toMontgomerySecret(seed);
    let secret: ReturnType<typeof x25519.getSharedSecret>;
    try {
      secret = x25519.getSharedSecret(montgomery, ed25519.utils.toMontgomery(publicKey(peerPublicKey)));
    } finally {
      montgomery.fill(0);
    }
    const shared = await crypto.subtle.importKey("raw", secret, "HKDF", false, ["deriveKey"]);
    secret.fill(0);
    const key = await crypto.subtle.deriveKey({ name: "HKDF", hash: "SHA-256", salt, info }, shared,
      { name: "AES-GCM", length: 256 }, false, ["encrypt", "decrypt"]);
    return { key, seed };
  } catch (error) {
    seed.fill(0);
    throw error;
  }
}

/** Encrypts and signs `key` for one recipient connection, for the `media.key` relay. */
export async function wrapSenderKey(context: VoiceKeyContext, identity: DeviceIdentity, recipientPublicKey: string,
  key: SenderKey): Promise<WrappedSenderKey> {
  checkKey(key);
  const fields = keyInfo(context, key.generation);
  const info = transcript(fields);
  const { key: aes, seed } = await wrapKey(identity, recipientPublicKey, info);
  try {
    const iv = crypto.getRandomValues(new Uint8Array(12));
    const raw = new Uint8Array(key.key);
    const encrypted = new Uint8Array(await crypto.subtle.encrypt({ name: "AES-GCM", iv, additionalData: info }, aes, raw));
    raw.fill(0);
    const message = new Uint8Array(iv.length + encrypted.length);
    message.set(iv);
    message.set(encrypted, iv.length);
    const ciphertext = encodeBase64Url(message);
    const signature = encodeBase64Url(ed25519.sign(transcript([...fields, ciphertext]), seed));
    return { generation: key.generation, ciphertext, signature };
  } finally {
    seed.fill(0);
  }
}

const wrappedCiphertext = /^[A-Za-z0-9_-]{59}$/;
const wrappedSignature = /^[A-Za-z0-9_-]{86}$/;

/** Checks the sender's signature and decrypts a key from `wrapSenderKey`. Throws if either fails. */
export async function unwrapSenderKey(context: VoiceKeyContext, identity: DeviceIdentity, senderPublicKey: string,
  message: WrappedSenderKey): Promise<SenderKey> {
  const { generation, ciphertext, signature } = message;
  checkGeneration(generation);
  if (!wrappedCiphertext.test(ciphertext) || !wrappedSignature.test(signature)) throw new Error("Invalid wrapped key.");
  const data = decodeBase64Url(ciphertext), signatureBytes = decodeBase64Url(signature);
  if (encodeBase64Url(data) !== ciphertext || encodeBase64Url(signatureBytes) !== signature) throw new Error("Invalid wrapped key.");
  const fields = keyInfo(context, generation);
  if (!ed25519.verify(signatureBytes, transcript([...fields, ciphertext]), publicKey(senderPublicKey), { zip215: false })) {
    throw new Error("The voice key signature could not be verified.");
  }
  const info = transcript(fields);
  const { key: aes, seed } = await wrapKey(identity, senderPublicKey, info);
  seed.fill(0);
  const key = new Uint8Array(await crypto.subtle.decrypt({ name: "AES-GCM", iv: data.subarray(0, 12), additionalData: info }, aes,
    data.subarray(12)));
  if (key.length !== 16) throw new Error("Invalid wrapped key.");
  return { key, generation };
}
