import { and, count, eq, gt, inArray, isNotNull, isNull, lte, or, sql, type SQL } from "drizzle-orm";
import { createPublicKey, randomUUID, verify } from "node:crypto";
import type { Config } from "../../config";
import { audit, DEFAULT_ROLE_KEY, INITIAL_ROLE, isBaseRole, roleIds, type Queries, type Role, type Store } from "../../database";
import { accountIdentities, accounts, accountRoles, bans, invitationRedemptions, invitations, profilePictures, refreshHistory, sessions, settings, setup } from "../../database/schema";
import { Credentials, equalDigest, randomToken } from "../../security/credentials";
import { fail, ProtocolError, RateLimit } from "../../security/errors";
import { RegistrationWork } from "../../security/registration-work";
import { deleteAccountData, deleteBannedAccountData, deleteSentMessages, removeReleasedAccounts } from "../account-removal";
import { PasswordWork } from "../../security/work";
import { activeAt, findSession, getAccount, hasOwner, isBanned, sessionColumns, type Account, type Session } from "./accounts";
import { IdentityChallenges, type AuthClient, type IdentityChallenge } from "./identity-challenges";
import { Invitations } from "./invitations";
import { decodeProfilePicture } from "./profile-picture";

export { accountRoleIds, banExpiry, isBanned, type Account, type Session } from "./accounts";

type IdentityProof = { id: string; signature: string };
/** A single-use token that opens one WebSocket connection for a session. */
type Ticket = { sessionId: string; accountId: string; expiresAt: number };
type RevokedSession = { id: string };

const passwordKey = "serverPasswordHash";
/** An Argon2id hash of the last non-empty `server.password` applied from the TOML, so only edits to it replace the saved password. */
const configuredPasswordKey = "configuredServerPassword";
const passwordOptions = { algorithm: "argon2id", memoryCost: 19456, timeCost: 2 } as const;

/** The single outstanding setup token, if one was issued and not yet redeemed. */
function setupRow(db: Queries) {
  return db.select().from(setup).where(eq(setup.id, 1)).get();
}
function unexpired(row: { expiresAt: number } | undefined): row is { expiresAt: number } {
  return Boolean(row && row.expiresAt > Date.now());
}
function getSetting(db: Queries, key: string) {
  return db.select({ value: settings.value }).from(settings).where(eq(settings.key, key)).get()?.value;
}
function putSetting(db: Queries, key: string, value: string) {
  db.insert(settings).values({ key, value }).onConflictDoUpdate({ target: settings.key, set: { value } }).run();
}

/**
 * Accounts, device identities, sessions and WebSocket tickets, the server password, Owner setup and
 * recovery, and registration. Invitations live in `auth.invitations`.
 */
export class Auth {
  private readonly identityChallenges = new IdentityChallenges();
  private readonly tickets = new Map<string, Ticket>();
  private readonly ticketsByAccount = new Map<string, number>();
  private readonly refreshRate: RateLimit;
  private readonly ticketRate: RateLimit;
  private readonly profileUpdateRate: RateLimit;
  readonly passwordLocked = process.env.VOICE_SERVER_PASSWORD !== undefined;
  private readonly environmentPasswordHash?: string;
  private readonly passwordWork = new PasswordWork();
  onRevoked: (sessionIds: Set<string>) => void = () => {};
  onAccountChanged: (accountId: string) => void = () => {};
  onAccountCreated: () => void = () => {};
  readonly invitations: Invitations;
  /** Proof-of-work that registration requires, see `authentication.registration_work`. */
  readonly registrationWork: RegistrationWork;

  constructor(private readonly db: Store, private readonly credentials: Credentials, private readonly config: Config) {
    this.invitations = new Invitations(db, credentials, config);
    this.registrationWork = new RegistrationWork(config.authentication.registration_work);
    this.refreshRate = new RateLimit(Math.max(4, config.limits.auth_per_minute));
    this.ticketRate = new RateLimit(Math.max(config.limits.connections_per_account, config.limits.auth_per_minute));
    this.profileUpdateRate = new RateLimit(config.limits.profile_updates_per_minute);
    if (this.passwordLocked && config.server.password) {
      this.environmentPasswordHash = Bun.password.hashSync(config.server.password, passwordOptions);
    }
  }

  account(id: string) { return getAccount(this.db, id); }
  updateAccount(id: string, displayName: string) {
    this.profileUpdateRate.take(id);
    const previous = this.account(id);
    if (previous.displayName === displayName) return previous;
    this.db.transaction((tx) => {
      tx.update(accounts).set({ displayName }).where(eq(accounts.id, id)).run();
      audit(tx, id, "account.profile_changed", id, { previousName: previous.displayName, displayName });
    }, { behavior: "immediate" });
    this.onAccountChanged(id);
    return { ...previous, displayName };
  }

  profilePicture(accountId: string) {
    const picture = this.db.select().from(profilePictures).where(eq(profilePictures.accountId, accountId)).get();
    return picture ? { avatarId: picture.revision, data: picture.data.toString("base64") } : { avatarId: null, data: null };
  }

  updateProfilePicture(accountId: string, encoded: string | null) {
    const data = encoded === null ? null : decodeProfilePicture(encoded);
    const avatarId = data ? randomUUID() : null;
    if (data && avatarId) {
      this.db.insert(profilePictures).values({ accountId, revision: avatarId, data })
        .onConflictDoUpdate({ target: profilePictures.accountId, set: { revision: avatarId, data } }).run();
    } else if (!this.db.delete(profilePictures).where(eq(profilePictures.accountId, accountId))
      .returning({ accountId: profilePictures.accountId }).get()) {
      return { avatarId };
    }
    this.onAccountChanged(accountId);
    return { avatarId };
  }

  hasOwner() { return hasOwner(this.db); }

  private passwordHash() {
    if (this.passwordLocked) return this.environmentPasswordHash;
    return getSetting(this.db, passwordKey);
  }

  passwordRequired() { return Boolean(this.passwordHash()); }

  /** Checks the server password, if one is set. `client` identifies the caller for fair queueing. */
  async verifyPassword(client: string, password?: string) {
    const hash = this.passwordHash();
    if (hash && (!password || !await this.passwordWork.run(client, () => Bun.password.verify(password, hash)))) fail("AUTH_FAILED");
    return hash;
  }

  async setServerPassword(authorize: () => Account, password: string | null) {
    if (this.passwordLocked) throw new ProtocolError("FORBIDDEN", "The server password is managed by the host.");
    const previous = this.passwordHash();
    const hash = password === null ? null :
      await this.passwordWork.run(authorize().id, () => Bun.password.hash(password, passwordOptions));
    const actor = authorize();
    this.db.transaction((tx) => {
      if (this.passwordHash() !== previous) fail("CONFLICT");
      if (hash === null) tx.delete(settings).where(eq(settings.key, passwordKey)).run();
      else putSetting(tx, passwordKey, hash);
      audit(tx, actor.id, "server.password_changed", null);
    }, { behavior: "immediate" });
    return { passwordRequired: hash !== null };
  }

  /**
   * Applies `server.password` from the TOML when it differs from the value last applied, so a host
   * can set, change or clear (`""`) the shared password, while a password saved in the app survives
   * restarts with an unchanged TOML.
   */
  syncConfiguredServerPassword(password: string) {
    // Stored values from older releases may not be Argon2 hashes, so verification can throw
    // "UnsupportedAlgorithm"; treat any failure to verify as "changed" instead of crashing.
    const safeVerify = (value: string, hash: string | undefined) => {
      if (!hash) return false;
      try { return Bun.password.verifySync(value, hash); }
      catch { return false; }
    };
    const applied = getSetting(this.db, configuredPasswordKey);
    if (password ? Boolean(applied && safeVerify(password, applied)) : !applied) return;
    const previous = this.passwordHash();
    const unchanged = password ? Boolean(previous && safeVerify(password, previous)) : !previous;
    const hash = !password ? null : unchanged ? previous! : Bun.password.hashSync(password, passwordOptions);
    this.db.transaction((tx) => {
      if (this.passwordHash() !== previous) fail("CONFLICT");
      if (!unchanged) {
        if (hash === null) tx.delete(settings).where(eq(settings.key, passwordKey)).run();
        else putSetting(tx, passwordKey, hash);
        audit(tx, null, "server.password_changed", null);
      }
      if (hash === null) tx.delete(settings).where(eq(settings.key, configuredPasswordKey)).run();
      else putSetting(tx, configuredPasswordKey, hash);
    }, { behavior: "immediate" });
  }

  /** An unexpired setup token, issued from the CLI, waits to restore an Owner to a server that has one. */
  ownerRecoveryPending() {
    return hasOwner(this.db) && unexpired(setupRow(this.db));
  }

  issueSetup(renew = false) {
    return this.db.transaction((tx) => {
      // Once an Owner exists, only the host's CLI can issue a token, to recover ownership.
      if (!renew && hasOwner(tx)) return null;
      if (!renew && setupRow(tx)) return null;
      const token = randomToken();
      const expiresAt = Date.now() + this.config.authentication.setup_seconds * 1000;
      const fields = { digest: this.credentials.digest("setup", token), expiresAt };
      tx.insert(setup).values({ id: 1, ...fields }).onConflictDoUpdate({ target: setup.id, set: fields }).run();
      audit(tx, null, "setup.issued", null);
      return { token, expiresAt };
    }, { behavior: "immediate" });
  }

  /** Removes the identity's deleted account once its ban has ended, so the identity counts as new again. */
  private releaseIdentity(publicKey: string) {
    this.db.transaction((tx) => {
      const row = tx.select({ accountId: accountIdentities.accountId }).from(accountIdentities)
        .where(eq(accountIdentities.publicKey, publicKey)).get();
      if (row) removeReleasedAccounts(tx, [row.accountId]);
    }, { behavior: "immediate" });
  }

  async bootstrap(client: string, token: string, name: string, device: string, identity: IdentityChallenge, password?: string) {
    if (hasOwner(this.db) && !this.ownerRecoveryPending()) fail("NOT_FOUND");
    this.releaseIdentity(identity.publicKey);
    const hash = await this.verifyPassword(client, password);
    const { result, created, revoked, demoted } = this.db.transaction((tx) => {
      const row = setupRow(tx);
      const recovery = hasOwner(tx);
      if (recovery && !unexpired(row)) fail("NOT_FOUND");
      if (this.passwordHash() !== hash) fail("CONFLICT");
      if (!unexpired(row) || !equalDigest(row.digest, this.credentials.digest("setup", token))) fail("AUTH_FAILED");
      tx.delete(setup).where(eq(setup.id, row.id)).run();
      const existing = tx.select({ accountId: accountIdentities.accountId }).from(accountIdentities)
        .where(eq(accountIdentities.publicKey, identity.publicKey)).get();
      if (existing && isBanned(tx, existing.accountId)) fail("FORBIDDEN");
      // Recovery assumes the previous Owners' devices are lost: they lose Owner and every session.
      const { demoted, revoked } = recovery ? this.demoteOwners(tx, existing?.accountId) : { demoted: [], revoked: [] };
      if (existing) {
        tx.insert(accountRoles).values({ accountId: existing.accountId, role: roleIds.Owner }).onConflictDoNothing().run();
        audit(tx, existing.accountId, "setup.consumed", existing.accountId);
        const session = this.createSession(tx, existing.accountId, device);
        return { created: false, demoted, revoked: [...revoked, ...session.revoked],
          result: { account: getAccount(tx, existing.accountId), ...session.credentials } };
      }
      const result = this.createAccount(tx, name, device, roleIds.Owner, identity);
      audit(tx, result.account.id, "setup.consumed", result.account.id);
      return { created: true, result, revoked, demoted };
    }, { behavior: "immediate" });
    this.notifyRevoked(revoked);
    for (const id of demoted) this.onAccountChanged(id);
    if (created) this.onAccountCreated();
    else this.onAccountChanged(result.account.id);
    return result;
  }

  /** Removes Owner from every Owner account except `keep`, and revokes their sessions. */
  private demoteOwners(tx: Queries, keep?: string) {
    const demoted = tx.select({ accountId: accountRoles.accountId }).from(accountRoles)
      .where(eq(accountRoles.role, roleIds.Owner)).all().map(({ accountId }) => accountId).filter((id) => id !== keep);
    if (!demoted.length) return { demoted, revoked: [] };
    tx.delete(accountRoles).where(and(eq(accountRoles.role, roleIds.Owner), inArray(accountRoles.accountId, demoted))).run();
    const revoked = this.markRevoked(tx, inArray(sessions.accountId, demoted));
    for (const id of demoted) audit(tx, null, "setup.owner_demoted", id);
    return { demoted, revoked };
  }

  async register(client: string, name: string, device: string, identity: IdentityChallenge, invitation?: string, password?: string) {
    if (this.config.server.registration === "disabled") fail("FORBIDDEN");
    this.releaseIdentity(identity.publicKey);
    const hash = invitation ? undefined : await this.verifyPassword(client, password);
    const result = this.db.transaction((tx) => {
      if (!invitation && this.passwordHash() !== hash) fail("CONFLICT");
      const mode = this.config.server.registration;
      if (mode === "disabled") fail("FORBIDDEN");
      if (mode !== "open" && !invitation) fail("AUTH_FAILED");
      let invitationId: string | null = null;
      if (invitation) {
        const now = Date.now();
        const row = tx.select({ id: invitations.id, usesLeft: invitations.usesLeft }).from(invitations).where(and(
          eq(invitations.digest, this.credentials.digest("invitation", invitation)),
          isNull(invitations.revokedAt),
          or(isNull(invitations.expiresAt), gt(invitations.expiresAt, now)),
          or(isNull(invitations.usesLeft), gt(invitations.usesLeft, 0)),
          mode === "admin" ? eq(invitations.adminOnly, true) : undefined,
        )).get();
        if (!row) fail("AUTH_FAILED");
        invitationId = row.id;
        if (row.usesLeft !== null) tx.update(invitations).set({ usesLeft: row.usesLeft - 1 }).where(eq(invitations.id, row.id)).run();
      }
      const role = getSetting(tx, DEFAULT_ROLE_KEY) ?? INITIAL_ROLE;
      const result = this.createAccount(tx, name, device, role, identity, invitationId !== null);
      if (invitationId !== null) {
        tx.insert(invitationRedemptions).values({ accountId: result.account.id, invitationId, redeemedAt: Date.now() }).run();
      }
      audit(tx, result.account.id, "account.registered", result.account.id, { role, invitationId });
      return result;
    }, { behavior: "immediate" });
    this.onAccountCreated();
    return result;
  }

  private createAccount(db: Queries, name: string, device: string, role: Role, { publicKey, origin }: IdentityChallenge,
    joinedViaInvitation = false) {
    const length = Array.from(name).length;
    if (length < 4 || length > 32) fail("INVALID_REQUEST");
    if (db.select().from(accountIdentities).where(eq(accountIdentities.publicKey, publicKey)).get()) fail("CONFLICT");
    const id = randomUUID();
    const createdAt = Date.now();
    db.insert(accounts).values({ id, displayName: name, createdAt }).run();
    // Every account holds a base role. Owners are also Members, and a custom default role comes with Guest.
    const assigned = isBaseRole(role) ? [role] : [role, role === roleIds.Owner ? roleIds.Member : roleIds.Guest];
    db.insert(accountRoles).values(assigned.map((name) => ({ accountId: id, role: name }))).run();
    db.insert(accountIdentities).values({ accountId: id, publicKey, origin, joinedViaInvitation }).run();
    audit(db, id, "identity.attached", id);
    const { credentials } = this.createSession(db, id, device);
    return { account: getAccount(db, id), ...credentials };
  }

  challengeIdentity(client: AuthClient, serverId: string, operation: IdentityChallenge["operation"], publicKey: string, deviceName: string, origin: string) {
    return this.identityChallenges.issue(client, { serverId, operation, publicKey, deviceName, origin });
  }

  private proveIdentity(serverId: string, operation: IdentityChallenge["operation"], id: string, signature: string) {
    const challenge = this.identityChallenges.consume(id, serverId, operation);
    const { publicKey, deviceName, expiresAt, origin } = challenge;
    const raw = Buffer.from(publicKey, "base64url");
    const proof = Buffer.from(signature, "base64url");
    if (raw.length !== 32 || raw.toString("base64url") !== publicKey || proof.length !== 64) fail("AUTH_FAILED");
    const key = createPublicKey({ key: { kty: "OKP", crv: "Ed25519", x: publicKey }, format: "jwk" });
    const transcript = JSON.stringify(["korero-identity-v1", serverId, origin, operation, id, publicKey, "", deviceName, expiresAt]);
    if (!verify(null, Buffer.from(transcript), key, proof)) fail("AUTH_FAILED");
    return challenge;
  }

  proveEnrollment(serverId: string, operation: "register" | "bootstrap", deviceName: string, proof: IdentityProof) {
    const challenge = this.proveIdentity(serverId, operation, proof.id, proof.signature);
    if (challenge.deviceName !== deviceName) fail("AUTH_FAILED");
    return challenge;
  }

  async loginIdentity(client: string, serverId: string, id: string, signature: string, password?: string) {
    const { publicKey, deviceName, origin } = this.proveIdentity(serverId, "login", id, signature);
    this.releaseIdentity(publicKey);
    // Look the identity up first so a throwaway key cannot be used to test server passwords.
    const identity = this.db.select({ origin: accountIdentities.origin, joinedViaInvitation: accountIdentities.joinedViaInvitation }).from(accountIdentities)
      .where(eq(accountIdentities.publicKey, publicKey)).get();
    if (!identity) fail("NOT_FOUND");
    // Check the enrolled origin only after proof of key ownership.
    if (identity.origin !== origin) fail("AUTH_FAILED");
    const hash = identity.joinedViaInvitation ? undefined : await this.verifyPassword(client, password);
    const { result, revoked } = this.db.transaction((tx) => {
      const row = tx.select().from(accountIdentities).where(eq(accountIdentities.publicKey, publicKey)).get();
      if (!row) fail("NOT_FOUND");
      if (!row.joinedViaInvitation && this.passwordHash() !== hash) fail("CONFLICT");
      if (isBanned(tx, row.accountId)) fail("FORBIDDEN");
      const { credentials, revoked } = this.createSession(tx, row.accountId, deviceName);
      return { result: { account: getAccount(tx, row.accountId), ...credentials }, revoked };
    }, { behavior: "immediate" });
    this.notifyRevoked(revoked);
    return result;
  }

  private createSession(db: Queries, accountId: string, deviceName: string) {
    const now = Date.now();
    const active = and(eq(sessions.accountId, accountId), activeAt(now));
    const { total } = db.select({ total: count() }).from(sessions).where(active).get()!;
    const overflow = total + 1 - this.config.authentication.max_sessions;
    const revoked = overflow > 0 ? this.markRevoked(db, inArray(sessions.id,
      db.select({ id: sessions.id }).from(sessions).where(active)
        .orderBy(sessions.createdAt, sql`rowid`).limit(overflow))) : [];
    for (const { id } of revoked) audit(db, accountId, "session.revoked", id, { reason: "session_limit" });

    const sessionId = randomUUID();
    const accessToken = randomToken();
    const refreshToken = randomToken();
    const accessExpiresAt = now + this.config.authentication.access_seconds * 1000;
    const refreshExpiresAt = now + this.config.authentication.refresh_seconds * 1000;
    db.insert(sessions).values({
      id: sessionId, accountId, deviceName, createdAt: now, lastActive: now, expiresAt: refreshExpiresAt,
      accessDigest: this.credentials.digest("access", accessToken), accessExpires: accessExpiresAt,
      refreshDigest: this.credentials.digest("refresh", refreshToken),
    }).run();
    return { credentials: { sessionId, accessToken, refreshToken, accessExpiresAt, refreshExpiresAt }, revoked };
  }

  getSession(id: string) { return findSession(this.db, eq(sessions.id, id)); }
  access(header?: string | null) {
    const token = header?.match(/^Bearer ([A-Za-z0-9_-]{43})$/i)?.[1];
    if (!token) fail("AUTH_FAILED");
    const now = Date.now();
    const session = this.db.select(sessionColumns).from(sessions).where(and(
      eq(sessions.accessDigest, this.credentials.digest("access", token)), gt(sessions.accessExpires, now), activeAt(now),
    )).get();
    if (!session || isBanned(this.db, session.accountId)) fail("AUTH_FAILED");
    this.touch(session, now);
    return session;
  }

  touch(session: Session, now = Date.now()) {
    if (now - session.lastActive < 60000) return;
    this.db.update(sessions).set({ lastActive: now }).where(and(eq(sessions.id, session.id), lte(sessions.lastActive, now - 60000))).run();
    session.lastActive = now;
  }

  refresh(token: string, limitInvalid: () => void) {
    const result = this.db.transaction((tx) => {
      const now = Date.now();
      const old = this.credentials.digest("refresh", token);
      const session = findSession(tx, eq(sessions.refreshDigest, old), now);
      const previous = session ? undefined : tx.select().from(refreshHistory).where(eq(refreshHistory.digest, old)).get();
      const active = session ?? (previous && findSession(tx, eq(sessions.id, previous.sessionId), now));
      if (!active || isBanned(tx, active.accountId)) {
        limitInvalid();
        fail("AUTH_FAILED");
      }
      if (previous && now - previous.replacedAt > this.config.authentication.refresh_retry_seconds * 1000) {
        const revoked = this.markRevoked(tx, eq(sessions.id, active.id));
        audit(tx, active.accountId, "session.reuse_detected", active.id);
        return { ok: false as const, revoked };
      }
      this.refreshRate.take(active.id);
      const credentials = {
        accessToken: this.credentials.successor("access", token),
        refreshToken: this.credentials.successor("refresh", token),
      };
      if (session) {
        const accessExpiresAt = now + this.config.authentication.access_seconds * 1000;
        const refreshExpiresAt = now + this.config.authentication.refresh_seconds * 1000;
        const successorDigest = this.credentials.digest("refresh", credentials.refreshToken);
        tx.insert(refreshHistory).values({ digest: old, sessionId: session.id, replacedAt: now, successorDigest }).run();
        tx.update(sessions).set({
          refreshDigest: successorDigest, accessDigest: this.credentials.digest("access", credentials.accessToken),
          accessExpires: accessExpiresAt, expiresAt: refreshExpiresAt, lastActive: now,
        }).where(eq(sessions.id, session.id)).run();
        return { ok: true as const, credentials: { sessionId: session.id, ...credentials, accessExpiresAt, refreshExpiresAt } };
      }
      if (!previous || !equalDigest(active.refreshDigest, previous.successorDigest)) fail("REFRESH_RETRY");
      return { ok: true as const, credentials: {
        sessionId: active.id, ...credentials, accessExpiresAt: active.accessExpires, refreshExpiresAt: active.expiresAt,
      } };
    });
    if (!result.ok) { this.notifyRevoked(result.revoked); fail("AUTH_FAILED"); }
    return result.credentials;
  }

  private markRevoked(db: Queries, ...filters: (SQL | undefined)[]) {
    return db.update(sessions).set({ revokedAt: Date.now() }).where(and(isNull(sessions.revokedAt), ...filters))
      .returning({ id: sessions.id }).all();
  }
  private notifyRevoked(rows: RevokedSession[]) {
    if (!rows.length) return;
    const ids = new Set(rows.map(({ id }) => id));
    for (const [digest, ticket] of this.tickets) if (ids.has(ticket.sessionId)) this.deleteTicket(digest, ticket);
    this.onRevoked(ids);
  }

  revoke(accountId: string, sessionId?: string, actorId = accountId) {
    const revoked = this.db.transaction((tx) => {
      const rows = this.markRevoked(tx, eq(sessions.accountId, accountId), sessionId ? eq(sessions.id, sessionId) : undefined);
      if (rows.length) audit(tx, actorId, sessionId ? "session.revoked" : "sessions.revoked_all", sessionId ?? accountId);
      return rows;
    }, { behavior: "immediate" });
    this.notifyRevoked(revoked);
  }

  ban(actorId: string, accountId: string, expiresAt: number | null) {
    const revoked = this.db.transaction((tx) => {
      const values = { accountId, actorId, expiresAt };
      tx.insert(bans).values(values).onConflictDoUpdate({ target: bans.accountId, set: { actorId, expiresAt } }).run();
      const rows = this.markRevoked(tx, eq(sessions.accountId, accountId));
      deleteSentMessages(tx, accountId);
      audit(tx, actorId, "moderation.ban", accountId);
      return rows;
    }, { behavior: "immediate" });
    this.notifyRevoked(revoked);
  }

  /** Fails unless the account may delete itself: the last Owner may not leave the server without one. */
  requireDeletable(accountId: string, db: Queries = this.db) {
    const account = getAccount(db, accountId);
    if (account.roles.includes(roleIds.Owner)) {
      const { total } = db.select({ total: count() }).from(accountRoles).where(eq(accountRoles.role, roleIds.Owner)).get()!;
      if (total <= 1) throw new ProtocolError("CONFLICT", "Make another account an Owner before deleting this profile.");
    }
  }

  /**
   * Deletes the account, its messages and sessions. Its connections should already be closed. A banned account keeps
   * only its row, identity and ban, so the identity stays banned until the ban ends.
   */
  deleteAccount(accountId: string) {
    const revoked = this.db.transaction((tx) => {
      this.requireDeletable(accountId, tx);
      const rows = this.markRevoked(tx, eq(sessions.accountId, accountId));
      const banned = isBanned(tx, accountId);
      if (banned) deleteBannedAccountData(tx, accountId);
      else deleteAccountData(tx, accountId);
      audit(tx, null, "account.deleted", accountId, { banned });
      return rows;
    }, { behavior: "immediate" });
    this.notifyRevoked(revoked);
  }

  /**
   * The account behind a signed `delete` identity challenge. Unlike signing in, this needs neither the server password
   * nor an unbanned account, so banned members can still delete their data.
   */
  proveDeletion(serverId: string, id: string, signature: string) {
    const { publicKey, origin } = this.proveIdentity(serverId, "delete", id, signature);
    this.releaseIdentity(publicKey);
    const identity = this.db.select({ accountId: accountIdentities.accountId, origin: accountIdentities.origin }).from(accountIdentities)
      .where(eq(accountIdentities.publicKey, publicKey)).get();
    if (!identity) fail("NOT_FOUND");
    if (identity.origin !== origin) fail("AUTH_FAILED");
    return identity.accountId;
  }

  listSessions(session: Session) {
    const { id, deviceName, createdAt, lastActive, expiresAt } = sessions;
    return this.db.select({ id, deviceName, createdAt, lastActive, expiresAt }).from(sessions)
      .where(and(eq(sessions.accountId, session.accountId), activeAt(Date.now()))).orderBy(createdAt).all()
      .map((entry) => ({ ...entry, current: entry.id === session.id }));
  }

  sweep(now: number, persistent: boolean) {
    for (const [digest, ticket] of this.tickets) if (ticket.expiresAt <= now) this.deleteTicket(digest, ticket);
    if (persistent) {
      this.db.transaction((tx) => removeReleasedAccounts(tx), { behavior: "immediate" });
      const expired = this.db.select({ id: sessions.id }).from(sessions)
        .where(or(lte(sessions.expiresAt, now), isNotNull(sessions.revokedAt))).limit(1000);
      this.db.delete(sessions).where(inArray(sessions.id, expired)).run();
    }
  }

  ticket(session: Session) {
    const { accountId, id: sessionId } = session;
    this.ticketRate.take(accountId);
    this.sweep(Date.now(), false);
    const totalLimit = Math.max(64, this.config.server.max_users * 8);
    const accountLimit = Math.min(totalLimit / 2, Math.max(8, this.config.limits.connections_per_account * 2));
    const pending = this.ticketsByAccount.get(accountId) ?? 0;
    if (this.tickets.size >= totalLimit || pending >= accountLimit) fail("LIMIT");
    const ticket = randomToken();
    const expiresAt = Date.now() + this.config.authentication.ticket_seconds * 1000;
    this.tickets.set(this.credentials.digest("ticket", ticket), { sessionId, accountId, expiresAt });
    this.ticketsByAccount.set(accountId, pending + 1);
    return { ticket, expiresAt };
  }

  private deleteTicket(digest: string, { accountId }: Ticket) {
    this.tickets.delete(digest);
    const remaining = this.ticketsByAccount.get(accountId)! - 1;
    if (remaining) this.ticketsByAccount.set(accountId, remaining);
    else this.ticketsByAccount.delete(accountId);
  }

  consumeTicket(token: string) {
    const digest = this.credentials.digest("ticket", token);
    const ticket = this.tickets.get(digest);
    if (!ticket) fail("AUTH_FAILED");
    this.deleteTicket(digest, ticket);
    if (ticket.expiresAt <= Date.now()) fail("AUTH_FAILED");
    const session = this.getSession(ticket.sessionId);
    if (!session || isBanned(this.db, session.accountId)) fail("AUTH_FAILED");
    return session;
  }
}
