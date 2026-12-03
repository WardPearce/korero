import { expect, test } from "bun:test";
import { createContactNonce, generateIdentity, signContactProof, verifyContactProof } from "../src";

test("contact proof requires the same private key and is bound to both accounts, the server and the nonce", async () => {
  const holder = await generateIdentity();
  const impostor = await generateIdentity();
  const context = { origin: "https://server-a.example", serverId: "server-a", requesterId: "alice-a", holderId: "bob-a", nonce: createContactNonce() };
  const signature = await signContactProof(context, holder);
  expect(verifyContactProof(context, holder.publicKey, signature)).toBe(true);
  expect(verifyContactProof(context, holder.publicKey, await signContactProof(context, impostor))).toBe(false);
  for (const alternate of [
    { origin: "https://server-b.example" }, { serverId: "server-b" }, { requesterId: "alice-b" },
    { holderId: "bob-b" }, { nonce: createContactNonce() },
  ]) expect(verifyContactProof({ ...context, ...alternate }, holder.publicKey, signature)).toBe(false);

  const second = { origin: "https://server-b.example", serverId: "server-b", requesterId: "alice-b", holderId: "bob-b", nonce: createContactNonce() };
  expect(verifyContactProof(second, holder.publicKey, await signContactProof(second, holder))).toBe(true);
  expect(verifyContactProof(context, holder.publicKey + "=", signature)).toBe(false);
});
