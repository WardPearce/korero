import { ed25519 } from "@noble/curves/ed25519.js";
import { decodeBase64Url, encodeBase64Url, signIdentity, type DeviceIdentity } from "./identity.js";

/** Both clients fill in the server and their own account from the authenticated connection. */
export interface ContactProofContext {
  origin: string;
  serverId: string;
  requesterId: string;
  holderId: string;
  nonce: string;
}

function fields({ origin, serverId, requesterId, holderId, nonce }: ContactProofContext, publicKey: string) {
  return ["korero-direct-contact-proof-v1", origin, serverId, requesterId, holderId, publicKey, nonce];
}

function canonicalBytes(value: string, size: number) {
  if (typeof value !== "string" || value.length !== Math.ceil(size * 4 / 3)) return;
  const bytes = decodeBase64Url(value);
  if (bytes.length === size && encodeBase64Url(bytes) === value) return bytes;
}

export function isContactNonce(nonce: string) {
  try { return Boolean(canonicalBytes(nonce, 32)); }
  catch { return false; }
}

export function createContactNonce() {
  return encodeBase64Url(crypto.getRandomValues(new Uint8Array(32)));
}

export function signContactProof(context: ContactProofContext, identity: DeviceIdentity) {
  if (!isContactNonce(context.nonce)) throw new Error("Invalid contact challenge.");
  return signIdentity(identity, fields(context, identity.publicKey));
}

export function verifyContactProof(context: ContactProofContext, publicKey: string, signature: string) {
  try {
    const key = canonicalBytes(publicKey, 32);
    const proof = canonicalBytes(signature, 64);
    return Boolean(key && proof && isContactNonce(context.nonce) &&
      ed25519.verify(proof, new TextEncoder().encode(JSON.stringify(fields(context, publicKey))), key, { zip215: false }));
  } catch { return false; }
}
