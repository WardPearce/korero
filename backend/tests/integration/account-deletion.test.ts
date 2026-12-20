import { expect, test } from "bun:test";
import { randomBytes } from "node:crypto";
import { LOBBY, roleIds } from "../../src/database";
import { randomToken } from "../../src/security/credentials";
import { fixture, testIdentity, until } from "../server";

type Message = { id: string; senderId: string };
type Page = { messages: { id: string }[]; next: unknown };
const envelope = (accountId: string) => ({
  accountId,
  id: crypto.randomUUID(),
  nonce: randomBytes(12).toString("base64url"),
  ciphertext: randomBytes(25).toString("base64url"),
  signature: randomBytes(64).toString("base64url"),
});

for (const action of ["kick", "ban"] as const) {
  test(`a ${action} deletes the account's channel and direct messages and tells clients`, async () => {
    const server = await fixture();
    try {
      const owner = await server.owner();
      const member = await server.register("Member");
      const bystander = await server.register("Bystander");
      const ownerWs = await server.ws(owner);
      const memberWs = await server.ws(member);
      const bystanderWs = await server.ws(bystander);
      try {
        for (const socket of [ownerWs, memberWs, bystanderWs]) await socket.rpc("channel.join", { channelId: LOBBY });
        const kept = await bystanderWs.rpc<{ messageId: string }>("message.send", { channelId: LOBBY, text: "Stays" });
        await memberWs.rpc("message.send", { channelId: LOBBY, text: "Spam" });
        await memberWs.rpc("message.react", { channelId: LOBBY, messageId: kept.messageId, emoji: "👍", reacted: true });
        await memberWs.rpc("direct.send", envelope(owner.account.id));
        await bystanderWs.rpc("direct.send", envelope(member.account.id));

        await ownerWs.rpc(`moderation.${action}`, { accountId: member.account.id });
        await until(() => bystanderWs.received.some(({ type, payload }) =>
          type === "messages.purged" && payload.accountId === member.account.id), Boolean);

        const history = await ownerWs.rpc<Message[]>("message.history", { channelId: LOBBY });
        expect(history.map(({ id }) => id)).toEqual([kept.messageId]);
        // Reactions on others' messages stay; only the account's own messages go.
        expect(history[0]).toMatchObject({ reactions: [{ emoji: "👍", count: 1 }] });
        expect((await ownerWs.rpc<Page>("direct.history", { accountId: member.account.id })).messages).toEqual([]);
        // Messages sent to the account are not the account's to lose.
        expect((await bystanderWs.rpc<Page>("direct.history", { accountId: member.account.id })).messages).toHaveLength(1);
        const audit = await server.call<{ events: { action: string; targetId: string }[] }>(
          "/api/v1/admin/audit?prefix=moderation", undefined, owner.accessToken);
        expect(audit.payload.events).toEqual(expect.arrayContaining([
          expect.objectContaining({ action: `moderation.${action}`, targetId: member.account.id }),
        ]));
      } finally {
        for (const socket of [ownerWs, memberWs, bystanderWs]) socket.close();
      }
    } finally { await server.cleanup(); }
  });
}

test("members can delete their profile, except as the last Owner", async () => {
  const server = await fixture();
  try {
    const owner = await server.owner();
    const memberIdentity = testIdentity();
    const member = await server.register("Member", memberIdentity);
    const moderator = await server.register("Moderator");
    const target = await server.register("Target");
    const muted = await server.register("Muted");
    await server.call("/api/v1/admin/accounts/roles", { accountId: moderator.account.id, role: roleIds.Moderator }, owner.accessToken, "POST");
    await server.call("/api/v1/admin/accounts/roles", { accountId: moderator.account.id, role: roleIds.Administrator }, owner.accessToken, "POST");

    // The only Owner cannot leave the server without one.
    expect(await server.fail("/api/v1/account", undefined, owner.accessToken, "DELETE"))
      .toMatchObject({ status: 409, payload: { error: { code: "CONFLICT" } } });

    const ownerWs = await server.ws(owner);
    const memberWs = await server.ws(member);
    const moderatorWs = await server.ws(moderator);
    const mutedWs = await server.ws(muted);
    try {
      for (const socket of [ownerWs, memberWs, moderatorWs, mutedWs]) await socket.rpc("channel.join", { channelId: LOBBY });
      const kept = await ownerWs.rpc<{ messageId: string }>("message.send", { channelId: LOBBY, text: "Owner note" });
      await memberWs.rpc("message.send", { channelId: LOBBY, text: "Goodbye" });
      await memberWs.rpc("message.react", { channelId: LOBBY, messageId: kept.messageId, emoji: "👋", reacted: true });
      await memberWs.rpc("direct.send", envelope(owner.account.id));
      await ownerWs.rpc("direct.send", envelope(member.account.id));

      // A moderator's bans, mutes and invitations outlive or leave with their account.
      const invitation = await moderatorWs.rpc<{ token: string }>("invitation.create", { uses: 1 });
      await moderatorWs.rpc("moderation.ban", { accountId: target.account.id });
      await moderatorWs.rpc("moderation.mute", { connectionId: mutedWs.state.connectionId, muted: true });
      expect((await server.call("/api/v1/account", undefined, moderator.accessToken, "DELETE")).response.status).toBe(200);
      await moderatorWs.closed;
      expect((await server.fail("/api/v1/auth/identity/login", await server.proof("login", testIdentity()))).status).toBe(404);
      // Banned accounts cannot use their sessions; they delete themselves with an identity proof instead.
      expect((await server.fail("/api/v1/account", undefined, target.accessToken, "DELETE")).status).toBe(401);
      type Listing = { accounts: { id: string; banned: boolean }[] };
      const listing = (await server.call<Listing>("/api/v1/admin/accounts", undefined, owner.accessToken)).payload.accounts;
      expect(listing.find(({ id }) => id === target.account.id)).toMatchObject({ banned: true });
      expect(listing.some(({ id }) => id === moderator.account.id)).toBe(false);
      const invitations = await server.call<{ invitations: { id: string }[] }>("/api/v1/admin/invitations", undefined, owner.accessToken);
      expect(invitations.payload.invitations).toEqual([]);
      expect(invitation.token).toBeString();
      // Anyone who may mute can lift a server mute whose actor is gone.
      await ownerWs.rpc("moderation.mute", { connectionId: mutedWs.state.connectionId, muted: false });

      // Deleting a profile removes its messages, closes its connections and ends its sessions.
      expect((await server.call("/api/v1/account", undefined, member.accessToken, "DELETE")).response.status).toBe(200);
      await memberWs.closed;
      await until(() => ownerWs.received.some(({ type, payload }) =>
        type === "messages.purged" && payload.accountId === member.account.id), Boolean);
      const history = await ownerWs.rpc<Message[]>("message.history", { channelId: LOBBY });
      expect(history.map(({ id }) => id)).toEqual([kept.messageId]);
      expect(history[0]).not.toHaveProperty("reactions");
      expect((await ownerWs.rpc<Page>("direct.history", { accountId: member.account.id })).messages).toEqual([]);
      await expect(ownerWs.rpc("direct.peer", { accountId: member.account.id })).rejects.toThrow("NOT_FOUND");
      expect((await server.fail("/api/v1/account", undefined, member.accessToken)).status).toBe(401);
      expect((await server.fail("/api/v1/auth/refresh", { refreshToken: member.refreshToken })).status).toBe(401);
      expect((await server.fail("/api/v1/auth/identity/login", await server.proof("login", memberIdentity))).status).toBe(404);
      const audit = await server.call<{ events: { action: string; actorId: string | null; targetId: string }[] }>(
        "/api/v1/admin/audit?prefix=account", undefined, owner.accessToken);
      expect(audit.payload.events.filter(({ action }) => action === "account.deleted")).toEqual([
        expect.objectContaining({ actorId: null, targetId: moderator.account.id }),
        expect.objectContaining({ actorId: null, targetId: member.account.id }),
      ].reverse());

      // The same identity can join again as a new account.
      const returned = await server.register("Member again", memberIdentity);
      expect(returned.account.id).not.toBe(member.account.id);
    } finally {
      for (const socket of [ownerWs, memberWs, moderatorWs, mutedWs]) socket.close();
    }
  } finally { await server.cleanup(); }
});

test("banned members delete everything but their ban, which outlives the deletion", async () => {
  const server = await fixture();
  const login = "/api/v1/auth/identity/login";
  const remove = "/api/v1/auth/identity/delete";
  try {
    const owner = await server.owner();
    const bannedIdentity = testIdentity();
    const banned = await server.register("Banned member", bannedIdentity);
    const timedIdentity = testIdentity();
    const timed = await server.register("Timed member", timedIdentity);
    const ownerWs = await server.ws(owner);
    const bannedWs = await server.ws(banned);
    try {
      await bannedWs.rpc("channel.join", { channelId: LOBBY });
      const kept = await ownerWs.rpc<{ messageId: string }>("message.send", { channelId: LOBBY, text: "Owner note" });
      await bannedWs.rpc("message.react", { channelId: LOBBY, messageId: kept.messageId, emoji: "👍", reacted: true });
      await bannedWs.rpc("direct.block", { accountId: owner.account.id, blocked: true });
      await ownerWs.rpc("moderation.ban", { accountId: banned.account.id });
      await ownerWs.rpc("moderation.ban", { accountId: timed.account.id, expiresInSeconds: 1 });

      // Only the identity's own key can ask, and an unknown identity has nothing to delete.
      expect((await server.fail(remove, await server.proof("delete", testIdentity()))).status).toBe(404);
      expect((await server.fail(remove, await server.proof("login", bannedIdentity))).status).toBe(401);
      expect((await server.call(remove, await server.proof("delete", bannedIdentity))).response.status).toBe(200);
      expect((await server.call(remove, await server.proof("delete", bannedIdentity))).response.status).toBe(200);

      const history = await ownerWs.rpc<Message[]>("message.history", { channelId: LOBBY });
      expect(history).toEqual([expect.not.objectContaining({ reactions: expect.anything() })]);
      await expect(ownerWs.rpc("direct.peer", { accountId: banned.account.id })).rejects.toThrow("NOT_FOUND");
      type Listing = { accounts: { id: string; displayName: string; roles: string[]; banned: boolean; deleted: boolean; editable: boolean }[] };
      const listed = async () => (await server.call<Listing>("/api/v1/admin/accounts", undefined, owner.accessToken)).payload.accounts
        .find(({ id }) => id === banned.account.id);
      expect(await listed()).toEqual(expect.objectContaining({
        displayName: "Deleted account", roles: [], banned: true, deleted: true, editable: false,
      }));
      expect((await server.fail("/api/v1/admin/accounts/roles", { accountId: banned.account.id, role: roleIds.Member },
        owner.accessToken, "POST")).status).toBe(404);

      // The identity stays banned: it can neither sign in nor register again.
      expect((await server.fail(login, await server.proof("login", bannedIdentity))).status).toBe(403);
      const again = await server.call<{ error?: unknown }>("/api/v1/auth/register", {
        displayName: "Returning", deviceName: "Test", work: await server.work(), identity: await server.proof("register", bannedIdentity),
      });
      expect(again.response.status).toBe(409);

      // Lifting the ban removes what was left, so the identity can start over.
      await ownerWs.rpc("moderation.unban", { accountId: banned.account.id });
      expect(await listed()).toBeUndefined();
      expect((await server.fail(login, await server.proof("login", bannedIdentity))).status).toBe(404);
      expect((await server.register("Returning", bannedIdentity)).account.id).not.toBe(banned.account.id);

      // A timed ban ends by itself, which releases the identity the same way.
      expect((await server.call(remove, await server.proof("delete", timedIdentity))).response.status).toBe(200);
      expect((await server.fail(login, await server.proof("login", timedIdentity))).status).toBe(403);
      await Bun.sleep(1100);
      expect((await server.fail(login, await server.proof("login", timedIdentity))).status).toBe(404);
      expect((await server.register("Timed again", timedIdentity)).account.id).not.toBe(timed.account.id);
    } finally {
      ownerWs.close();
      bannedWs.close();
    }
  } finally { await server.cleanup(); }
});

test("hosted accounts can be deleted with their credentials, freeing the username and storage", async () => {
  const server = await fixture({ environment: { VOICE_REMOTE_ACCOUNT_HOST_REGISTRATION: "open", VOICE_LIMITS_HOSTED_ACCOUNT_BYTES: "500" } });
  const path = "/api/v1/hosted-account/";
  const account = { username: "leaving", credential: randomToken() };
  const encryptedData = "A".repeat(200);
  try {
    expect((await server.call(path + "register", { ...account, encryptedData })).response.status).toBe(201);
    expect((await server.fail(path + "delete", { ...account, credential: randomToken() })).status).toBe(401);
    expect((await server.fail(path + "delete", { username: "missing", credential: account.credential })).status).toBe(401);
    expect((await server.call(path + "delete", account)).response.status).toBe(200);
    expect((await server.fail(path + "login", account)).status).toBe(401);
    expect((await server.fail(path + "delete", account)).status).toBe(401);
    // The deleted account's bytes no longer count against the provider's budget.
    const replacement = { username: "leaving", credential: randomToken() };
    expect((await server.call(path + "register", { ...replacement, encryptedData: "B".repeat(200) })).response.status).toBe(201);
    expect((await server.call(path + "login", replacement)).payload).toEqual({ revision: 1, encryptedData: "B".repeat(200) });
  } finally { await server.cleanup(); }
});
