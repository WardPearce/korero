import { and, eq, getTableColumns, gt, inArray, isNull, or, type SQL } from "drizzle-orm";
import { roleIds, sortRoles, type Queries, type Role } from "../../database";
import { accountRoles, accounts, bans, profilePictures, rolesTable, sessions } from "../../database/schema";
import { fail } from "../../security/errors";

/** `roles` is ordered by rank, highest first, and `role` is the highest (display) role. */
export type Account = typeof accounts.$inferSelect & { roles: Role[]; /** The highest-ranked held role, absent when the account holds none. */ role?: Role; avatarId: string | null };

const { accessDigest: _, ...sessionColumns } = getTableColumns(sessions);
/** A session without its access token digest, which never leaves the auth module. */
export type Session = Omit<typeof sessions.$inferSelect, "accessDigest">;
export { sessionColumns };

/** Returns the IDs of the roles each account holds, ordered by rank, highest first. */
export function accountRoleIds(db: Queries, ids: readonly string[]) {
  const held = new Map<string, { id: Role; rank: number }[]>(ids.map((id) => [id, []]));
  if (!ids.length) return new Map<string, Role[]>();
  for (const row of db.select({ accountId: accountRoles.accountId, id: rolesTable.id, rank: rolesTable.rank }).from(accountRoles)
    .innerJoin(rolesTable, eq(accountRoles.role, rolesTable.id)).where(inArray(accountRoles.accountId, [...ids])).all()) {
    held.get(row.accountId)?.push(row);
  }
  return new Map([...held].map(([id, rows]) => [id, sortRoles(rows)]));
}

export function getAccount(db: Queries, id: string): Account {
  const row = db.select({ ...getTableColumns(accounts), avatarId: profilePictures.revision })
    .from(accounts).leftJoin(profilePictures, eq(accounts.id, profilePictures.accountId)).where(eq(accounts.id, id)).get();
  const roles = row && accountRoleIds(db, [id]).get(id);
  if (!row || !roles) fail("NOT_FOUND");
  return { ...row, roles, role: roles[0] };
}

export function hasOwner(db: Queries) {
  return !!db.select({ id: accountRoles.accountId }).from(accountRoles).where(eq(accountRoles.role, roleIds.Owner)).limit(1).get();
}

/** Administrators and Owners, who see and manage every invitation. */
export function isAdministrator(account: Account) {
  return account.roles.includes(roleIds.Administrator) || account.roles.includes(roleIds.Owner);
}

/** The active ban's expiry: `null` when permanent, `undefined` when the account is not banned. */
export function banExpiry(db: Queries, accountId: string): number | null | undefined {
  return db.select({ expiresAt: bans.expiresAt }).from(bans)
    .where(and(eq(bans.accountId, accountId), or(isNull(bans.expiresAt), gt(bans.expiresAt, Date.now())))).get()?.expiresAt;
}

export function isBanned(db: Queries, accountId: string) {
  return banExpiry(db, accountId) !== undefined;
}

/** Sessions that are neither revoked nor expired at `now`. */
export function activeAt(now: number) { return and(isNull(sessions.revokedAt), gt(sessions.expiresAt, now)); }

export function findSession(db: Queries, condition: SQL, now = Date.now()) {
  return db.select(sessionColumns).from(sessions).where(and(condition, activeAt(now))).get();
}
