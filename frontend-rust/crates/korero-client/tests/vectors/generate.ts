// Regenerates identity.json from the TypeScript SDK: `bun tests/vectors/generate.ts > tests/vectors/identity.json`
// (run from crates/korero-client, with the SDK dependencies installed).
import { ed25519 } from "@noble/curves/ed25519.js";
import { encodeBase64Url, signIdentity, identityFromPrivateKey, exportIdentity } from "../../../../../sdk/src/identity.ts";
const seed = Uint8Array.from({ length: 32 }, (_, i) => i * 7 + 1);
const pub = ed25519.getPublicKey(seed);
const hdr = [0x30, 0x51, 2, 1, 1, 0x30, 5, 6, 3, 0x2b, 0x65, 0x70, 4, 0x22, 4, 0x20];
const privateKey = encodeBase64Url(Uint8Array.of(...hdr, ...seed, 0x81, 0x21, 0, ...pub));
const identity = identityFromPrivateKey(privateKey);
const transcript = ["korero-identity-v1", "1a2b3c4d-0000-4000-8000-000000000001", "https://127.0.0.1:8443", "login",
  "challenge-id_123", identity.publicKey, "", "Wār's \"desktop\" ✓", 1767225600123];
const signature = await signIdentity(identity, transcript);
const exported = await exportIdentity(privateKey, "correct horse battery staple");
console.log(JSON.stringify({ seedHex: Buffer.from(seed).toString("hex"), privateKey, publicKey: identity.publicKey,
  transcript, transcriptJson: JSON.stringify(transcript), signature, exported, passphrase: "correct horse battery staple" }, null, 2));
