import { and, desc, eq, isNull, sql } from "drizzle-orm";
import { alias, integer, sqliteTable } from "drizzle-orm/sqlite-core";
import { randomUUID } from "node:crypto";
import type { Config } from "../../config";
import { audit, type Store } from "../../database";
import { accounts, invitationRedemptions, invitations } from "../../database/schema";
import { randomToken, type Credentials } from "../../security/credentials";
import { fail, ProtocolError } from "../../security/errors";
import { isAdministrator, type Account } from "./accounts";

const invitationRow = sqliteTable("invitations", { rowId: integer("rowid") });
const invitationDetails = {
  id: invitations.id, createdBy: invitations.createdBy, expiresAt: invitations.expiresAt,
  usesLeft: invitations.usesLeft, revokedAt: invitations.revokedAt,
  uses: sql<number>`(SELECT count(*) FROM ${invitationRedemptions} WHERE ${invitationRedemptions.invitationId} = ${invitations.id})`.mapWith(Number),
};
const inviter = alias(accounts, "inviter");
const maxAnalyticsRedemptions = 200;

/** Administrators see every invitation; others only their own. */
function scope(actor: Account) {
  return isAdministrator(actor) ? undefined : eq(invitations.createdBy, actor.id);
}

/**
 * Invitation links for registering. Only a digest of each token is stored. Redeeming one happens
 * during registration, in `Auth.register`.
 */
export class Invitations {
  constructor(private readonly db: Store, private readonly credentials: Credentials, private readonly config: Config) {}

  /** Expires after `expiresInSeconds` or at `expiresAt` (not both), and after `uses` registrations when given. */
  create(actor: Account, expiresInSeconds?: number, uses?: number, expiresAt?: number) {
    const adminOnly = isAdministrator(actor);
    if (this.config.server.registration === "admin" && !adminOnly) fail("FORBIDDEN");
    const now = Date.now();
    if (expiresAt !== undefined && (expiresInSeconds !== undefined || expiresAt <= now)) {
      throw new ProtocolError("INVALID_REQUEST", "Choose a future expiration date.");
    }
    const expiration = expiresAt ?? (expiresInSeconds ? now + expiresInSeconds * 1000 : null);
    const token = randomToken();
    const id = randomUUID();
    this.db.transaction((tx) => {
      tx.insert(invitations).values({
        id, digest: this.credentials.digest("invitation", token), createdBy: actor.id,
        expiresAt: expiration, usesLeft: uses ?? null, adminOnly,
      }).run();
      audit(tx, actor.id, "invitation.created", id);
    }, { behavior: "immediate" });
    return { id, token, expiresAt: expiration, usesLeft: uses ?? null };
  }

  /** Newest first. With revoked ones included, only the latest 100. */
  list(actor: Account, includeRevoked = true) {
    const query = this.db.select(invitationDetails).from(invitations)
      .where(and(scope(actor), includeRevoked ? undefined : isNull(invitations.revokedAt)))
      .orderBy(desc(invitationRow.rowId));
    return includeRevoked ? query.limit(100).all() : query.all();
  }

  /** Who invited whom. Administrators see every invitation, including revoked ones; others see their own. */
  analytics(actor: Account) {
    const visible = scope(actor);
    const created = this.db.select({ accountId: invitations.createdBy, displayName: inviter.displayName, uses: invitationDetails.uses })
      .from(invitations).innerJoin(inviter, eq(inviter.id, invitations.createdBy)).where(visible).all();
    const inviters = new Map<string, { accountId: string; displayName: string; invitations: number; uses: number }>();
    for (const row of created) {
      const entry = inviters.get(row.accountId) ?? { accountId: row.accountId, displayName: row.displayName, invitations: 0, uses: 0 };
      entry.invitations++;
      entry.uses += row.uses;
      inviters.set(row.accountId, entry);
    }
    const redemptions = this.db.select({
      invitationId: invitationRedemptions.invitationId, redeemedAt: invitationRedemptions.redeemedAt,
      accountId: accounts.id, displayName: accounts.displayName,
      invitedBy: inviter.id, invitedByName: inviter.displayName,
    }).from(invitationRedemptions)
      .innerJoin(invitations, eq(invitations.id, invitationRedemptions.invitationId))
      .innerJoin(accounts, eq(accounts.id, invitationRedemptions.accountId))
      .innerJoin(inviter, eq(inviter.id, invitations.createdBy))
      .where(visible)
      .orderBy(desc(invitationRedemptions.redeemedAt), desc(invitationRedemptions.accountId))
      .limit(maxAnalyticsRedemptions).all();
    return {
      inviters: [...inviters.values()].sort((a, b) => b.uses - a.uses || b.invitations - a.invitations || a.displayName.localeCompare(b.displayName)),
      redemptions,
    };
  }

  update(actor: Account, id: string, changes: { expiresAt?: number | null; usesLeft?: number | null }) {
    const { expiresAt, usesLeft } = changes;
    if (expiresAt === undefined && usesLeft === undefined) fail("INVALID_REQUEST");
    if (expiresAt != null && expiresAt <= Date.now()) {
      throw new ProtocolError("INVALID_REQUEST", "Choose a future expiration date.");
    }
    return this.db.transaction((tx) => {
      const updated = tx.update(invitations).set({ expiresAt, usesLeft })
        .where(and(eq(invitations.id, id), isNull(invitations.revokedAt), scope(actor)))
        .returning(invitationDetails).get();
      if (!updated) fail("NOT_FOUND");
      audit(tx, actor.id, "invitation.updated", id);
      return updated;
    }, { behavior: "immediate" });
  }

  revoke(actor: Account, id: string) {
    this.db.transaction((tx) => {
      const revoked = tx.update(invitations).set({ revokedAt: Date.now() })
        .where(and(eq(invitations.id, id), isNull(invitations.revokedAt), scope(actor)))
        .returning({ id: invitations.id }).get();
      if (!revoked) fail("NOT_FOUND");
      audit(tx, actor.id, "invitation.revoked", id);
    }, { behavior: "immediate" });
  }
}
