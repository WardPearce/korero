import { ed25519, x25519 } from "@noble/curves/ed25519.js";
import { decodeBase64Url, encodeBase64Url, identitySeed } from "./identity.js";
import type { DirectMessage } from "./types.js";
import type { DeviceIdentity } from "./identity.js";

export type DirectPeer = { accountId: string; displayName: string; publicKey: string };
export type DirectPacket = Pick<DirectMessage, "id" | "nonce" | "ciphertext" | "signature"> & { accountId: string };
export type DirectCursor = Pick<DirectMessage, "id" | "createdAt">;
export type DirectPage = { messages: DirectMessage[]; next: DirectCursor | null };
/**
 * A file sent with a direct message. The server holds only its ciphertext, which `key` decrypts. The list travels
 * inside the signed, encrypted message, so the server never sees names or keys.
 */
export type DirectAttachment = { name: string; size: number; key: string };

const encoder = new TextEncoder();
const decoder = new TextDecoder("utf-8", { fatal: true });
const transcript = (fields: unknown[]) => encoder.encode(JSON.stringify(fields));
const richMessagePrefix = "\0korero-rich-message-v1\n";
const stickerUuid = /^[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}$/;
const attachmentKey = /^[A-Za-z0-9_-]{43}$/;
/** Files one direct message can carry, as for channel messages. */
export const maxDirectAttachments = 10;
const attachmentContext = encoder.encode("korero-direct-attachment-v1");

const unsafeNameCharacters = /[\u0000-\u001f\u007f/:\\]/g;

/** A file name that a direct message can carry: no control or path characters, at most 255 characters. */
export function directAttachmentName(name: string) {
  let safe = "";
  for (const character of name.replace(unsafeNameCharacters, "_")) {
    if (safe.length + character.length > 255) break;
    safe += character;
  }
  return safe || "file";
}

function validAttachment(value: unknown): value is DirectAttachment {
  if (!value || typeof value !== "object") return false;
  const { name, size, key } = value as Record<string, unknown>;
  return typeof name === "string" && name.length > 0 && name.length <= 255 && !name.match(unsafeNameCharacters) &&
    typeof size === "number" && Number.isSafeInteger(size) && size > 0 && typeof key === "string" && attachmentKey.test(key);
}

export type DirectContent = { text: string; html?: string; stickerId?: string; attachments?: DirectAttachment[] };

export function encodeDirectContent(text: string, html?: string, stickerId?: string, attachments: DirectAttachment[] = []) {
  if (stickerId !== undefined && !stickerUuid.test(stickerId)) throw new Error("Invalid sticker ID.");
  if (attachments.length > maxDirectAttachments || !attachments.every(validAttachment) || (stickerId && attachments.length)) {
    throw new Error("Invalid attachments.");
  }
  const files = attachments.length ? { attachments: attachments.map(({ name, size, key }) => ({ name, size, key })) } : {};
  return html || stickerId || attachments.length ? richMessagePrefix + JSON.stringify({ text, html: html ?? "", stickerId, ...files }) : text;
}

export function decodeDirectContent(value: string): DirectContent {
  if (value.startsWith(richMessagePrefix)) {
    try {
      const content = JSON.parse(value.slice(richMessagePrefix.length));
      if (typeof content?.text === "string") {
        const stickerId = typeof content.stickerId === "string" && stickerUuid.test(content.stickerId) ? content.stickerId : undefined;
        if (stickerId) return { text: content.text, ...(content.html && typeof content.html === "string" ? { html: content.html } : {}), stickerId };
        const attachments = Array.isArray(content.attachments)
          ? (content.attachments as unknown[]).slice(0, maxDirectAttachments).filter(validAttachment)
            .map(({ name, size, key }) => ({ name, size, key }))
          : [];
        if (typeof content.html === "string") return { text: content.text, html: content.html, ...(attachments.length ? { attachments } : {}) };
      }
    } catch {
      // An unrecognized payload can still be displayed as plain text.
    }
  }
  return { text: value };
}

/**
 * Encrypts a file for a direct message under a fresh key. The result is the nonce followed by the AES-GCM
 * ciphertext; the key goes into the message with `encodeDirectContent`.
 */
export async function encryptDirectAttachment(file: Uint8Array<ArrayBuffer>) {
  const raw = crypto.getRandomValues(new Uint8Array(32));
  const key = await crypto.subtle.importKey("raw", raw, "AES-GCM", false, ["encrypt"]);
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const ciphertext = new Uint8Array(await crypto.subtle.encrypt({ name: "AES-GCM", iv, additionalData: attachmentContext }, key, file));
  const data = new Uint8Array(iv.length + ciphertext.length);
  data.set(iv);
  data.set(ciphertext, iv.length);
  const encoded = encodeBase64Url(raw);
  raw.fill(0);
  return { key: encoded, data };
}

/** Decrypts a file from `encryptDirectAttachment`; fails if the ciphertext was changed. */
export async function decryptDirectAttachment(key: string, data: Uint8Array<ArrayBuffer>) {
  if (!attachmentKey.test(key) || data.length <= 28) throw new Error("Invalid attachment.");
  const imported = await crypto.subtle.importKey("raw", decodeBase64Url(key), "AES-GCM", false, ["decrypt"]);
  return new Uint8Array(await crypto.subtle.decrypt({ name: "AES-GCM", iv: data.subarray(0, 12), additionalData: attachmentContext },
    imported, data.subarray(12)));
}

/** Decodes an account public key, rejecting non-canonical encodings and small-order or mixed-order points. */
export function publicKey(value: string) {
  const bytes = decodeBase64Url(value);
  if (bytes.length !== 32 || encodeBase64Url(bytes) !== value) throw new Error("Invalid conversation identity.");
  const point = ed25519.Point.fromBytes(bytes, false);
  if (!point.isTorsionFree() || point.isSmallOrder()) throw new Error("Invalid conversation identity.");
  return bytes;
}

export async function directConversation(serverId: string, ownId: string, identity: DeviceIdentity, peer: DirectPeer) {
  const seed = identitySeed(identity.privateKey);
  const ownKey = ed25519.getPublicKey(seed);
  if (encodeBase64Url(ownKey) !== identity.publicKey || ownId === peer.accountId || identity.publicKey === peer.publicKey) {
    throw new Error("Invalid conversation identity.");
  }
  const peerKey = publicKey(peer.publicKey);
  const participants = ownId < peer.accountId
    ? [[ownId, identity.publicKey], [peer.accountId, peer.publicKey]]
    : [[peer.accountId, peer.publicKey], [ownId, identity.publicKey]];
  const digest = await crypto.subtle.digest("SHA-256", transcript(["korero-direct-safety-code-v1", serverId, participants]));
  const safetyCode = Array.from(new Uint8Array(digest, 0, 16), (byte) => byte.toString(16).padStart(2, "0")).join("");
  const secret = x25519.getSharedSecret(ed25519.utils.toMontgomerySecret(seed), ed25519.utils.toMontgomery(peerKey));
  const shared = await crypto.subtle.importKey("raw", secret, "HKDF", false, ["deriveKey"]);
  secret.fill(0);
  const context = (senderId: string, recipientId: string, id: string) =>
    ["korero-direct-message-v1", serverId, senderId, recipientId, id];
  const derive = (info: Uint8Array<ArrayBuffer>) =>
    crypto.subtle.deriveKey({ name: "HKDF", hash: "SHA-256", salt: new Uint8Array(32), info },
      shared, { name: "AES-GCM", length: 256 }, false, ["encrypt", "decrypt"]);
  return {
    safetyCode,
    /** Encrypts a new message, or replacement content for the message `id` when editing. */
    async encrypt(text: string, id: string = crypto.randomUUID()): Promise<DirectPacket> {
      const iv = crypto.getRandomValues(new Uint8Array(12));
      const fields = context(ownId, peer.accountId, id);
      const additionalData = transcript(fields);
      const key = await derive(additionalData);
      const nonce = encodeBase64Url(iv);
      const ciphertext = encodeBase64Url(await crypto.subtle.encrypt({ name: "AES-GCM", iv, additionalData }, key, encoder.encode(text)));
      const signature = encodeBase64Url(ed25519.sign(transcript([...fields, nonce, ciphertext]), seed));
      return { accountId: peer.accountId, id, nonce, ciphertext, signature };
    },
    async decrypt(message: DirectMessage) {
      const { id, senderId, recipientId, nonce, ciphertext, signature } = message;
      const outgoing = senderId === ownId && recipientId === peer.accountId;
      const incoming = senderId === peer.accountId && recipientId === ownId;
      if (!outgoing && !incoming) throw new Error("The message belongs to a different conversation.");
      const fields = context(senderId, recipientId, id);
      if (!ed25519.verify(decodeBase64Url(signature), transcript([...fields, nonce, ciphertext]), outgoing ? ownKey : peerKey, { zip215: false })) {
        throw new Error("The message signature could not be verified.");
      }
      const additionalData = transcript(fields);
      const key = await derive(additionalData);
      const text = await crypto.subtle.decrypt({ name: "AES-GCM", iv: decodeBase64Url(nonce), additionalData }, key, decodeBase64Url(ciphertext));
      return decoder.decode(text);
    },
  };
}
