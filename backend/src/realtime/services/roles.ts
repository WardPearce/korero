import { and, eq, gt, inArray, isNull, notInArray, or, sql } from "drizzle-orm";
import { randomUUID } from "node:crypto";
import { audit, builtInRoleIds, defaultPermissions, MAX_ACCOUNT_ROLES, permissions, roleIds, roles, type Permission,
  type Role } from "../../database";
import { accountRoles, accounts, bans, channelOverrides, rolePermissions, rolesTable } from "../../database/schema";
import { accountRoleIds, banExpiry, type Account } from "../../modules/auth";
import { fail, ProtocolError } from "../../security/errors";
import { configurableRoles, registrationGrants } from "../constants";
import type { Hub } from "../hub";
import type { AccountFilter } from "../types";

type RoleChanges = { name?: string; permissions?: Permission[]; mentionable?: boolean; badgeHidden?: boolean; talkPower?: number };

/** Defining roles, assigning them to accounts, and the account listing role managers work from. */
export class Roles {
  constructor(private readonly hub: Hub) {}

  private get permissions() { return this.hub.permissions; }

  /** A page of accounts with what the actor may do to each, plus the role definitions they may edit. */
  listAccounts(accountId: string, filter: AccountFilter = {}) {
    const { db } = this.hub;
    const actor = this.hub.authorize(accountId, "manageRoles");
    const { after, role, status } = filter;
    const search = filter.search?.trim();
    const escaped = search?.replace(/[\\%_]/g, (character) => `\\${character}`);
    const activeBans = db.select({ accountId: bans.accountId }).from(bans)
      .where(or(isNull(bans.expiresAt), gt(bans.expiresAt, Date.now())));
    const rows = db.select({ id: accounts.id, displayName: accounts.displayName, badge: accounts.badge, deletedAt: accounts.deletedAt })
      .from(accounts).where(and(
        after ? gt(accounts.id, after) : undefined,
        // Names match anywhere; IDs only by prefix, since every hex character appears in most IDs.
        escaped ? or(sql`${accounts.displayName} LIKE ${`%${escaped}%`} ESCAPE '\\'`,
          sql`${accounts.id} LIKE ${`${escaped}%`} ESCAPE '\\'`) : undefined,
        role ? inArray(accounts.id, db.select({ accountId: accountRoles.accountId }).from(accountRoles).where(eq(accountRoles.role, role))) : undefined,
        status === "banned" ? inArray(accounts.id, activeBans) : status === "active" ? notInArray(accounts.id, activeBans) : undefined,
      )).orderBy(accounts.id).limit(51).all();
    const page = rows.slice(0, 50);
    const held = accountRoleIds(db, page.map(({ id }) => id));
    const manageable = new Set(this.permissions.assignableRoles(actor));
    const actorCanBan = this.permissions.allowed(actor, "ban");
    const actorRank = this.permissions.effectiveRank(actor);
    const accountsPage = page.map((row) => {
      const { deletedAt, ...fields } = row;
      const roles = held.get(row.id)!;
      const account = { ...fields, role: roles[0], roles };
      const bannedUntil = banExpiry(db, account.id);
      // An account deleted while banned only remains so its ban can be lifted.
      const deleted = deletedAt !== null;
      return {
        ...account,
        ...deleted ? { deleted } : {},
        editable: !deleted && this.permissions.effectiveRank(account) < actorRank,
        badgeEditable: !deleted && this.permissions.canSetBadge(actor, account),
        bannable: actorCanBan && this.permissions.canBan(actor, account),
        banned: bannedUntil !== undefined,
        bannedUntil: bannedUntil ?? null,
      };
    });
    const canDefineRoles = this.permissions.isAdministrator(actor);
    const customRoles = this.permissions.customRoleIds();
    return { accounts: accountsPage, next: rows.length > 50 ? accountsPage.at(-1)!.id : null,
      roles: [...manageable], allRoles: [...builtInRoleIds, ...customRoles],
      builtInRoles: canDefineRoles ? roles.map((builtIn) => {
        const id = roleIds[builtIn];
        return { ...this.permissions.definition(id), editable: configurableRoles.has(id) && manageable.has(id),
          renamable: this.permissions.canRenameRole(actor, id), defaultPermissions: [...defaultPermissions[builtIn]] };
      }) : [],
      customRoles: canDefineRoles ? customRoles.map((id) => ({ ...this.permissions.definition(id), renamable: this.permissions.canRenameRole(actor, id) })) : [],
      assignablePermissions: canDefineRoles ? permissions.filter((permission) => this.permissions.allowed(actor, permission)) : [],
      canDefineRoles, defaultRole: this.hub.settings.defaultRole, registrationPermissions: [...registrationGrants] };
  }

  addRole(actor: Account, accountId: string, role: Role) { return this.changeRole(actor, accountId, role, true); }
  removeRole(actor: Account, accountId: string, role: Role) { return this.changeRole(actor, accountId, role, false); }

  /** Requires outranking every role the account holds and controlling the changed role's grants. */
  private changeRole(actor: Account, accountId: string, role: Role, add: boolean) {
    const { hub, permissions } = this;
    permissions.require(actor, "manageRoles");
    const target = hub.auth.account(accountId);
    if (target.deletedAt || !permissions.exists(role)) fail("NOT_FOUND");
    if (permissions.effectiveRank(target) >= permissions.effectiveRank(actor) || !permissions.canManageRole(actor, role)) fail("FORBIDDEN");
    if (target.roles.includes(role) === add) return { roles: target.roles };
    if (add && target.roles.length >= MAX_ACCOUNT_ROLES) {
      throw new ProtocolError("CONFLICT", `An account can hold at most ${MAX_ACCOUNT_ROLES} roles.`);
    }
    permissions.authorizeRoleSetChange(actor, target.roles, add ? [...target.roles, role] : target.roles.filter((held) => held !== role));
    const roles = hub.db.transaction((tx) => {
      if (add) tx.insert(accountRoles).values({ accountId, role }).run();
      else tx.delete(accountRoles).where(and(eq(accountRoles.accountId, accountId), eq(accountRoles.role, role))).run();
      const roles = accountRoleIds(tx, [accountId]).get(accountId)!;
      audit(tx, actor.id, add ? "role.added" : "role.removed", accountId, { role, roleName: permissions.nameOf(role) ?? null, roles });
      return roles;
    }, { behavior: "immediate" });
    hub.accountChanged(accountId);
    hub.accountsRevision++;
    // Other role managers refresh their account listings.
    const managers = hub.connections.everyone()
      .filter((peer) => peer.account!.id !== accountId && permissions.allowed(peer.account!, "manageRoles"));
    hub.connections.broadcast(managers, "state.invalidated", {});
    return { roles };
  }

  setBadge(actorId: string, accountId: string, label: string | null) {
    const actor = this.hub.authorize(actorId, "manageRoles");
    const target = this.hub.auth.account(accountId);
    if (target.deletedAt) fail("NOT_FOUND");
    if (!this.permissions.canSetBadge(actor, target)) fail("FORBIDDEN");
    const badge = label?.trim() ?? null;
    if (target.badge !== badge) {
      this.hub.db.transaction((tx) => {
        tx.update(accounts).set({ badge }).where(eq(accounts.id, accountId)).run();
        audit(tx, actor.id, "account.badge_changed", accountId, { previousBadge: target.badge, badge });
      }, { behavior: "immediate" });
      this.hub.accountChanged(accountId);
    }
    return { badge };
  }

  /** New roles are not mentionable and show their badge unless asked. */
  createRole(accountId: string, name: string, grants: Permission[], mentionable = false, badgeHidden = false, talkPower = 0) {
    const actor = this.authorizeAdministrator(accountId);
    this.requireUniqueName(name);
    const id = randomUUID();
    const unique = new Set(grants);
    this.authorizeGrants(actor, id, unique);
    const rank = this.permissions.nextCustomRank();
    this.hub.db.transaction((tx) => {
      tx.insert(rolesTable).values({ id, name, rank, mentionable, badgeHidden, talkPower }).run();
      if (unique.size) tx.insert(rolePermissions).values([...unique].map((permission) => ({ role: id, permission }))).run();
      audit(tx, actor.id, "role.created", id, { name, previousPermissions: [], permissions: [...unique], previousMentionable: false, mentionable,
        ...badgeHidden ? { badgeHidden } : {}, ...talkPower ? { talkPower } : {} });
    }, { behavior: "immediate" });
    this.permissions.addCustomRole(id, rank, { name, grants: unique, mentionable, badgeHidden, talkPower });
    this.hub.recheckAll();
    return this.permissions.definition(id);
  }

  /**
   * Omitted fields keep their current value. Renaming and hiding the badge need `canRenameRole`;
   * grant changes need the role to be editable.
   */
  editRole(accountId: string, id: Role, changes: RoleChanges) {
    const { permissions } = this;
    const actor = this.authorizeAdministrator(accountId);
    const previousName = permissions.nameOf(id);
    if (previousName === undefined) fail("NOT_FOUND");
    const name = changes.name?.trim() ?? previousName;
    const renaming = name !== previousName;
    if (renaming) {
      if (!permissions.canRenameRole(actor, id)) fail("FORBIDDEN");
      this.requireUniqueName(name, id);
    }
    const previousBadgeHidden = permissions.isBadgeHidden(id);
    const badgeHidden = changes.badgeHidden ?? previousBadgeHidden;
    const redisplaying = badgeHidden !== previousBadgeHidden;
    if (redisplaying && !permissions.canRenameRole(actor, id)) fail("FORBIDDEN");
    const previousPermissions = [...permissions.grantsOf(id) ?? []];
    const previousMentionable = permissions.isMentionable(id);
    const unique = new Set(changes.permissions ?? previousPermissions);
    const nextMentionable = changes.mentionable ?? previousMentionable;
    const sameGrants = previousPermissions.length === unique.size && previousPermissions.every((permission) => unique.has(permission));
    // Supplying grants is checked even when they match, as it always was.
    if (changes.permissions !== undefined || changes.mentionable !== undefined) {
      if (!permissions.isCustom(id) && !configurableRoles.has(id)) fail("FORBIDDEN");
      if (!permissions.canManageRole(actor, id)) fail("FORBIDDEN");
      this.authorizeGrants(actor, id, unique);
    }
    const regranting = !sameGrants || nextMentionable !== previousMentionable;
    const previousTalkPower = permissions.talkPower(id);
    const talkPower = changes.talkPower ?? previousTalkPower;
    const retalking = talkPower !== previousTalkPower;
    // Any role ranked below the actor may have its talk power tuned, including Administrator for an Owner.
    if (retalking && !permissions.canManageRole(actor, id)) fail("FORBIDDEN");
    if (!renaming && !redisplaying && !regranting && !retalking) return permissions.definition(id);
    this.hub.db.transaction((tx) => {
      if (renaming) {
        tx.update(rolesTable).set({ name }).where(eq(rolesTable.id, id)).run();
        audit(tx, actor.id, "role.renamed", id, { previousName, name });
      }
      if (redisplaying) {
        tx.update(rolesTable).set({ badgeHidden }).where(eq(rolesTable.id, id)).run();
        audit(tx, actor.id, "role.display_changed", id, { name, previousBadgeHidden, badgeHidden });
      }
      if (regranting) {
        tx.delete(rolePermissions).where(eq(rolePermissions.role, id)).run();
        tx.update(rolesTable).set({ mentionable: nextMentionable }).where(eq(rolesTable.id, id)).run();
        if (unique.size) tx.insert(rolePermissions).values([...unique].map((permission) => ({ role: id, permission }))).run();
        audit(tx, actor.id, "role.permissions_changed", id, {
          name, previousPermissions, permissions: [...unique],
          ...nextMentionable !== previousMentionable ? { previousMentionable, mentionable: nextMentionable } : {},
        });
      }
      if (retalking) {
        tx.update(rolesTable).set({ talkPower }).where(eq(rolesTable.id, id)).run();
        audit(tx, actor.id, "role.talk_power_changed", id, { name, previousTalkPower, talkPower });
      }
    }, { behavior: "immediate" });
    permissions.updateRole(id, { name, badgeHidden });
    if (retalking) permissions.setTalkPower(id, talkPower);
    if (regranting) permissions.regrant(id, unique, nextMentionable);
    if (regranting || retalking) {
      this.hub.recheckAll();
    } else this.hub.connections.invalidateAll();
    return permissions.definition(id);
  }

  deleteRole(accountId: string, id: Role) {
    const { permissions } = this;
    const actor = this.authorizeAdministrator(accountId);
    if (!permissions.isCustom(id)) fail("NOT_FOUND");
    if (!permissions.canManageRole(actor, id)) fail("FORBIDDEN");
    if (this.hub.settings.defaultRole === id) throw new ProtocolError("CONFLICT", "Choose a different default role before deleting this role.");
    const name = permissions.nameOf(id);
    this.hub.db.transaction((tx) => {
      if (tx.select().from(accountRoles).where(eq(accountRoles.role, id)).limit(1).get()) {
        throw new ProtocolError("CONFLICT", "Reassign accounts using this role before deleting it.");
      }
      tx.delete(channelOverrides).where(eq(channelOverrides.role, id)).run();
      tx.delete(rolePermissions).where(eq(rolePermissions.role, id)).run();
      tx.delete(rolesTable).where(eq(rolesTable.id, id)).run();
      audit(tx, actor.id, "role.deleted", id, { name: name ?? null });
    }, { behavior: "immediate" });
    permissions.removeCustomRole(id);
    this.hub.connections.invalidateAll();
    return {};
  }

  /** Defining roles needs `manageRoles` and at least Administrator rank. */
  private authorizeAdministrator(accountId: string) {
    const actor = this.hub.authorize(accountId, "manageRoles");
    if (!this.permissions.isAdministrator(actor)) fail("FORBIDDEN");
    return actor;
  }

  private requireUniqueName(name: string, except?: Role) {
    if (this.permissions.nameTaken(name, except)) throw new ProtocolError("CONFLICT", "A role with that name already exists.");
  }

  /** Checks that `actor` may give `id` exactly `grants`. */
  private authorizeGrants(actor: Account, id: Role, grants: Set<Permission>) {
    if (!this.permissions.holdsRoleGrants(actor, id, grants)) fail("FORBIDDEN");
    if (id === this.hub.settings.defaultRole && [...grants].some((permission) => !registrationGrants.has(permission))) {
      throw new ProtocolError("CONFLICT", "Choose a different default role before granting elevated permissions to this role.");
    }
  }
}
