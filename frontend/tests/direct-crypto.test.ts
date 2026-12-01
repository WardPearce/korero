import { expect, test } from "bun:test";
import { browserIdentity } from "../src/lib/identity/browser-identity";
import { decodeDirectContent, decryptDirectAttachment, directAttachmentName, directConversation, encodeDirectContent,
  encryptDirectAttachment } from "../src/lib/chat/direct-crypto";

test("both identities can read direct messages and detect altered content or routing", async () => {
  const [alice, bob, stranger] = await Promise.all([browserIdentity(), browserIdentity(), browserIdentity()]);
  const serverId = crypto.randomUUID();
  const from = { accountId: crypto.randomUUID(), displayName: "Alice", publicKey: alice.publicKey };
  const to = { accountId: crypto.randomUUID(), displayName: "Bob", publicKey: bob.publicKey };
  const [sender, receiver, differentServer, replacement] = await Promise.all([
    directConversation(serverId, from.accountId, alice, to),
    directConversation(serverId, to.accountId, bob, from),
    directConversation(crypto.randomUUID(), to.accountId, bob, from),
    directConversation(serverId, to.accountId, stranger, from),
  ]);

  expect(sender.safetyCode).toBe(receiver.safetyCode);
  expect(sender.safetyCode).not.toBe(replacement.safetyCode);
  expect(sender.safetyCode).not.toBe(differentServer.safetyCode);
  const text = "Private kōrero 🔒";
  const { accountId, ...sealed } = await sender.encrypt(text);
  expect(JSON.stringify(sealed)).not.toContain(text);
  const message = { ...sealed, senderId: from.accountId, recipientId: accountId, createdAt: Date.now() };
  expect(await sender.decrypt(message)).toBe(text);
  expect(await receiver.decrypt(message)).toBe(text);
  expect(encodeDirectContent(text)).toBe(text);
  expect(decodeDirectContent(await receiver.decrypt(message))).toEqual({ text });
  const html = "<p><strong>Private kōrero 🔒</strong></p>";
  const { accountId: recipientId, ...formatted } = await sender.encrypt(encodeDirectContent(text, html));
  expect(JSON.stringify(formatted)).not.toContain(html);
  expect(decodeDirectContent(await receiver.decrypt({
    ...formatted, senderId: from.accountId, recipientId, createdAt: Date.now(),
  }))).toEqual({ text, html });
  const ciphertext = (sealed.ciphertext[0] === "A" ? "B" : "A") + sealed.ciphertext.slice(1);
  await expect(receiver.decrypt({ ...message, ciphertext })).rejects.toThrow();
  await expect(receiver.decrypt({ ...message, id: crypto.randomUUID() })).rejects.toThrow();
  await expect(receiver.decrypt({ ...message, senderId: to.accountId, recipientId: from.accountId })).rejects.toThrow();
  await expect(differentServer.decrypt(message)).rejects.toThrow();
  await expect(replacement.decrypt(message)).rejects.toThrow();
});

test("direct content round-trips a sticker UUID", () => {
  const stickerId = "1e5aa447-c509-4090-8faa-63f277acbcae";
  expect(decodeDirectContent(encodeDirectContent("", undefined, stickerId))).toEqual({ text: "", stickerId });
});

test("an invalid sticker reference leaves the rest of the rich message readable", () => {
  const text = "Private kōrero";
  const html = "<p>Private kōrero</p>";
  const encoded = '\0korero-rich-message-v1\n' + JSON.stringify({ text, html, stickerId: "unknown" });
  expect(decodeDirectContent(encoded)).toEqual({ text, html });
});

test("direct message files decrypt only with their key and unchanged ciphertext", async () => {
  const file = crypto.getRandomValues(new Uint8Array(1000));
  const sealed = await encryptDirectAttachment(file);
  expect(sealed.data.length).toBe(file.length + 28);
  expect(await decryptDirectAttachment(sealed.key, sealed.data)).toEqual(file);
  const other = await encryptDirectAttachment(file);
  expect(other.key).not.toBe(sealed.key);
  await expect(decryptDirectAttachment(other.key, sealed.data)).rejects.toThrow();
  const altered = sealed.data.slice();
  altered[40]! ^= 1;
  await expect(decryptDirectAttachment(sealed.key, altered)).rejects.toThrow();
});

test("direct content carries file names and keys, and drops invalid entries", () => {
  const key = "A".repeat(43);
  const attachments = [{ name: "photo.png", size: 12, key }, { name: "notes.txt", size: 3, key }];
  expect(decodeDirectContent(encodeDirectContent("", undefined, undefined, attachments))).toEqual({ text: "", html: "", attachments });
  expect(decodeDirectContent(encodeDirectContent("Look", "<p>Look</p>", undefined, attachments.slice(1))))
    .toEqual({ text: "Look", html: "<p>Look</p>", attachments: attachments.slice(1) });
  expect(() => encodeDirectContent("", undefined, undefined, [{ name: "a/b", size: 1, key }])).toThrow();
  const forged = "\0korero-rich-message-v1\n" + JSON.stringify({ text: "x", html: "",
    attachments: [{ name: "../evil", size: 1, key }, { name: "ok.txt", size: 1, key: "short" }, { name: "fine.txt", size: 2, key }] });
  expect(decodeDirectContent(forged)).toEqual({ text: "x", html: "", attachments: [{ name: "fine.txt", size: 2, key }] });
  expect(directAttachmentName("a/b:c\u0000.txt")).toBe("a_b_c_.txt");
  expect(directAttachmentName("x".repeat(300))).toHaveLength(255);
});
