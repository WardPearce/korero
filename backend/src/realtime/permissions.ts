import { desc } from "drizzle-orm";
import { builtInRoleIds, channelPermissions, inheritedChannelPermissions, INITIAL_ROLE, LOBBY, permissions, roleIds, type Permission, type Role,
  type Store } from "../database";
import { channelOverrides, rolePermissions, rolesTable } from "../database/schema";
import type { Account } from "../modules/auth";
import { fail } from "../security/errors";
import type { ChannelCatalog } from "./catalog";
import { registrationGrants } from "./constants";
import type { Channel } from "./types";

type Holder = { roles: readonly Role[] };
type RoleDetails = { name: string; grants: Set<Permission>; mentionable: boolean; badgeHidden: boolean; talkPower: number };
const overrideKey = (role: Role, permission: Permission) => `${role}/${permission}`;

/**
 * Roles, their server-wide grants and per-channel overrides, and every decision built on them:
 * whether an account may do something, and whether one account may change another's access.
 */
export class Permissions {
  private readonly grants = new Map<Role, Set<Permission>>();
  /** Custom roles and their database rank. Built-in roles are not listed. */
  private readonly customRoles = new Map<Role, number>();
  /** Every role's current name, keyed by role ID. */
  private readonly names = new Map<Role, string>();
  /** Roles members may @mention; mentions of other roles are rejected. */
  private readonly mentionableRoles = new Set<Role>();
  /** Roles clients leave out of member badges. */
  private readonly badgeHiddenRoles = new Set<Role>();
  /** Each role's talk power. Roles not listed have none. */
  private readonly talkPowers = new Map<Role, number>();
  /** Overrides by channel ID, keyed by `role/permission`. */
  private readonly overrides = new Map<string, Map<string, boolean>>();
  /** Memoised results keyed by role set, channel and permission. Cleared whenever grants, overrides or the channel tree change. */
  private readonly cache = new Map<string, boolean>();

  constructor(db: Store, private readonly catalog: ChannelCatalog) {
    for (const { id, name, rank, mentionable, badgeHidden, talkPower } of db.select().from(rolesTable).orderBy(desc(rolesTable.rank)).all()) {
      this.names.set(id, name);
      this.talkPowers.set(id, talkPower);
      if (rank < 0) this.customRoles.set(id, rank);
      if (mentionable) this.mentionableRoles.add(id);
      if (badgeHidden) this.badgeHiddenRoles.add(id);
    }
    for (const { role, permission } of db.select().from(rolePermissions).all()) {
      const grants = this.grants.get(role) ?? new Set<Permission>();
      grants.add(permission as Permission);
      this.grants.set(role, grants);
    }
    for (const { channelId, role, permission, allow } of db.select().from(channelOverrides).all()) {
      const overrides = this.overrides.get(channelId) ?? new Map();
      overrides.set(`${role}/${permission}`, allow);
      this.overrides.set(channelId, overrides);
    }
  }

  // Role registry

  exists(role: Role) { return this.names.has(role); }
  isCustom(role: Role) { return this.customRoles.has(role); }
  nameOf(role: Role) { return this.names.get(role); }
  grantsOf(role: Role): ReadonlySet<Permission> | undefined { return this.grants.get(role); }
  isMentionable(role: Role) { return this.mentionableRoles.has(role); }
  isBadgeHidden(role: Role) { return this.badgeHiddenRoles.has(role); }
  mentionable() { return [...this.mentionableRoles]; }
  customRoleIds() { return [...this.customRoles.keys()]; }
  allRoleIds() { return [...builtInRoleIds, ...this.customRoles.keys()]; }

  /** Whether another role already uses this name, ignoring case. */
  nameTaken(name: string, except?: Role) {
    const folded = name.toLowerCase();
    return [...this.names].some(([id, other]) => id !== except && other.toLowerCase() === folded);
  }

  /** Negative database ranks distinguish custom roles from the fixed built-in ranks. */
  nextCustomRank() {
    return Math.min(0, ...this.customRoles.values()) - 1;
  }

  addCustomRole(id: Role, rank: number, { name, grants, mentionable, badgeHidden, talkPower }: RoleDetails) {
    this.customRoles.set(id, rank);
    this.talkPowers.set(id, talkPower);
    this.updateRole(id, { name, badgeHidden });
    this.regrant(id, grants, mentionable);
  }

  updateRole(id: Role, { name, badgeHidden }: { name: string; badgeHidden: boolean }) {
    this.names.set(id, name);
    if (badgeHidden) this.badgeHiddenRoles.add(id);
    else this.badgeHiddenRoles.delete(id);
  }

  regrant(id: Role, grants: Set<Permission>, mentionable: boolean) {
    if (mentionable) this.mentionableRoles.add(id);
    else this.mentionableRoles.delete(id);
    this.grants.set(id, grants);
    this.cache.clear();
  }

  removeCustomRole(id: Role) {
    this.names.delete(id);
    this.customRoles.delete(id);
    this.mentionableRoles.delete(id);
    this.badgeHiddenRoles.delete(id);
    this.talkPowers.delete(id);
    this.grants.delete(id);
    for (const overrides of this.overrides.values()) {
      for (const key of overrides.keys()) if (key.startsWith(`${id}/`)) overrides.delete(key);
    }
    this.cache.clear();
  }

  /** A role's name, grants and display flags, as clients see them. */
  definition(id: Role) {
    return { id, name: this.names.get(id)!, permissions: [...this.grants.get(id) ?? []], mentionable: this.mentionableRoles.has(id),
      badgeHidden: this.badgeHiddenRoles.has(id), talkPower: this.talkPower(id) };
  }

  // Talk power

  talkPower(role: Role) { return this.talkPowers.get(role) ?? 0; }
  setTalkPower(role: Role, talkPower: number) { this.talkPowers.set(role, talkPower); }

  /** The highest talk power among the account's roles, or 0 without any. */
  accountTalkPower(account: Holder) {
    return Math.max(0, ...account.roles.map((role) => this.talkPower(role)));
  }

  /** Every role, highest rank first. Custom roles sit between Moderator and Administrator. */
  byRank() {
    return [...builtInRoleIds].reverse().flatMap((id, index) => index === 2 ? [...this.customRoles.keys(), id] : [id]);
  }

  /** Roles new accounts may receive: none of their grants or channel allows go beyond a member's. */
  registrationRoles() {
    return [roleIds.Guest, INITIAL_ROLE, ...this.customRoles.keys()].filter((role) =>
      [...this.grants.get(role) ?? []].every((permission) => registrationGrants.has(permission)) &&
      [...this.overrides.values()].every((overrides) =>
        channelPermissions.every((permission) => registrationGrants.has(permission) || overrides.get(overrideKey(role, permission)) !== true)));
  }

  // Channel overrides

  overrideOf(channelId: string, role: Role, permission: Permission) {
    return this.overrides.get(channelId)?.get(overrideKey(role, permission)) ?? null;
  }

  setOverride(channelId: string, role: Role, permission: Permission, allow: boolean | null) {
    const key = overrideKey(role, permission);
    const overrides = this.overrides.get(channelId) ?? new Map<string, boolean>();
    if (allow === null) overrides.delete(key);
    else overrides.set(key, allow);
    this.overrides.set(channelId, overrides);
    this.cache.clear();
  }

  forgetChannel(id: string) {
    this.overrides.delete(id);
    this.cache.clear();
  }

  /** Call after any channel moves, since overrides inherit down the tree. */
  channelsChanged() {
    this.cache.clear();
  }

  // Decisions

  allowed(account: Holder, permission: Permission, channel?: Channel, reparented?: Channel) {
    return this.rolesAllowed(account.roles, permission, channel, reparented);
  }

  roleAllowed(role: Role, permission: Permission, channel?: Channel) {
    return this.rolesAllowed([role], permission, channel);
  }

  /**
   * Combines every held role. Owner always passes. Otherwise the nearest channel level with an override for any
   * held role decides, and an allow there beats a deny. Without one, any held role's server-wide grant allows.
   */
  rolesAllowed(held: readonly Role[], permission: Permission, channel?: Channel, reparented?: Channel) {
    if (held.includes(roleIds.Owner)) return true;
    // A proposed move affects both the moved channel and its descendants.
    const cacheable = !reparented && (!channel || this.catalog.get(channel.id) === channel);
    const key = `${held.join("\0")}\0${channel?.id ?? ""}\0${permission}`;
    const cached = cacheable ? this.cache.get(key) : undefined;
    if (cached !== undefined) return cached;
    const result = this.channelOverride(held, permission, channel, reparented) ?? held.some((role) => this.grants.get(role)?.has(permission));
    if (cacheable) {
      if (this.cache.size >= 100_000) this.cache.clear();
      this.cache.set(key, result);
    }
    return result;
  }

  /** The decision of the nearest channel level with an override for a held role, if any. */
  channelOverride(held: readonly Role[], permission: Permission, channel?: Channel, reparented?: Channel) {
    for (let current = channel; current; current = this.catalog.parentOf(current, reparented)) {
      const overrides = this.overrides.get(current.id);
      if (!overrides) continue;
      let denied = false;
      for (const role of held) {
        const override = overrides.get(overrideKey(role, permission));
        if (override) return true;
        if (override === false) denied = true;
      }
      if (denied) return false;
    }
    return undefined;
  }

  require(account: Holder, permission: Permission, channel?: Channel, reparented?: Channel) {
    if (!this.allowed(account, permission, channel, reparented)) fail("FORBIDDEN");
  }

  // Hierarchy

  rank(role: Role) {
    // Custom roles share a tier between Moderator and Administrator.
    if (this.customRoles.has(role)) return 2.5;
    const rank = builtInRoleIds.indexOf(role);
    return rank < 0 ? fail("NOT_FOUND") : rank;
  }

  /** An account's place in the hierarchy is that of its highest-ranked role; one without roles ranks below every role. */
  effectiveRank(account: Holder) {
    return Math.max(-1, ...account.roles.map((role) => this.rank(role)));
  }

  isAdministrator(account: Holder) {
    return this.effectiveRank(account) >= this.rank(roleIds.Administrator);
  }

  /** Roles ranked below the actor's highest role. */
  lowerRoles(actor: Holder) {
    const rank = this.effectiveRank(actor);
    return this.allRoleIds().filter((role) => this.rank(role) < rank);
  }

  /** Rejects acting on yourself or on someone who ranks at or above you. */
  requireSubordinate(actor: Account, target: Account) {
    if (target.id === actor.id || this.effectiveRank(actor) <= this.effectiveRank(target)) fail("FORBIDDEN");
  }

  /** Rank does not protect anyone from moves: anyone with `move` may move any other account, but not themselves. */
  requireMovable(actor: Account, target: Account) {
    if (target.id === actor.id) fail("FORBIDDEN");
  }

  /** Owners may badge anyone, themselves included. Others may badge only those ranked below them. */
  canSetBadge(actor: Account, target: { id: string; roles: readonly Role[] }) {
    if (actor.roles.includes(roleIds.Owner)) return true;
    return target.id !== actor.id && this.effectiveRank(target) < this.effectiveRank(actor);
  }

  /** Banning is reserved for accounts that cannot themselves ban other users. */
  canBan(actor: Account, target: { id: string; roles: readonly Role[] }) {
    return target.id !== actor.id && this.effectiveRank(target) < this.effectiveRank(actor) && !this.allowed(target, "ban");
  }

  // Delegation: an actor may only hand out access they hold themselves.

  holdsServerGrants(actor: Account, grants?: ReadonlySet<Permission>) {
    return [...grants ?? []].every((permission) => this.allowed(actor, permission));
  }

  holdsRoleGrants(actor: Account, role: Role, grants: ReadonlySet<Permission> | undefined = this.grants.get(role)) {
    if (actor.roles.includes(roleIds.Owner)) return true;
    if (!this.holdsServerGrants(actor, grants)) return false;
    // Effective grants can only differ from their parent where the role or one the actor holds has an override.
    for (const [channelId, overrides] of this.overrides) {
      for (const permission of inheritedChannelPermissions) {
        if (!overrides.has(overrideKey(role, permission)) && !actor.roles.some((held) => overrides.has(overrideKey(held, permission)))) continue;
        const channel = this.catalog.find(channelId);
        const granted = this.channelOverride([role], permission, channel) ?? grants?.has(permission);
        if (granted && !this.allowed(actor, permission, channel)) return false;
      }
    }
    return true;
  }

  canManageRole(actor: Account, role: Role) {
    return this.rank(role) < this.effectiveRank(actor) && this.holdsRoleGrants(actor, role);
  }

  /** Roles the actor may assign to others. */
  assignableRoles(actor: Account) {
    return this.lowerRoles(actor).filter((role) => this.holdsRoleGrants(actor, role));
  }

  /**
   * Owners may rename every role, Owner included: a name is only a label. Others need to manage the role.
   * The same rule covers hiding a role's badge, which is also only presentation.
   */
  canRenameRole(actor: Account, id: Role) {
    if (actor.roles.includes(roleIds.Owner)) return true;
    return this.isAdministrator(actor) && this.canManageRole(actor, id);
  }

  /**
   * Combining roles can unlock a permission that no single role grants on its own, for example when removing a role
   * lifts its channel deny. Wherever the change unlocks a permission, the actor must hold it there too.
   */
  authorizeRoleSetChange(actor: Account, before: readonly Role[], after: readonly Role[]) {
    for (const permission of permissions) {
      if (!this.rolesAllowed(before, permission) && this.rolesAllowed(after, permission)) this.require(actor, permission);
    }
    for (const channel of this.catalog.values()) {
      for (const permission of inheritedChannelPermissions) {
        if (!this.rolesAllowed(before, permission, channel) && this.rolesAllowed(after, permission, channel)) {
          this.require(actor, permission, channel);
        }
      }
    }
  }

  requireRolePermissionChange(actor: Account, role: Role, permission: Permission) {
    this.require(actor, "manageRoles");
    this.require(actor, permission);
    if (this.rank(role) >= this.effectiveRank(actor) || !this.holdsServerGrants(actor, this.grants.get(role))) fail("FORBIDDEN");
  }

  requireChannelRoleScope(actor: Account, scope: Channel, role: Role, permission: Permission, reparented?: Channel) {
    this.require(actor, "join", scope, reparented);
    this.require(actor, "editChannels", scope, reparented);
    this.require(actor, permission, scope, reparented);
    for (const grant of inheritedChannelPermissions) {
      if (this.rolesAllowed([role], grant, scope, reparented)) this.require(actor, grant, scope, reparented);
    }
  }

  authorizeRolePermissionChange(actor: Account, channel: Channel, role: Role, permission: Permission, affectsDescendants: boolean) {
    this.requireRolePermissionChange(actor, role, permission);
    if (actor.roles.includes(roleIds.Owner)) return;
    this.requireChannelRoleScope(actor, channel, role, permission);
    if (!affectsDescendants) return;

    // A nearer override shields its channel and subtree from this change.
    const key = overrideKey(role, permission);
    for (const descendant of this.catalog.values()) {
      let current = descendant;
      while (current !== channel && current.parentId && !this.overrides.get(current.id)?.has(key)) {
        current = this.catalog.find(current.parentId);
      }
      if (current === channel && descendant !== channel) this.requireChannelRoleScope(actor, descendant, role, permission);
    }
  }

  canManageChannelPermissions(actor: Account, channel: Channel) {
    return this.allowed(actor, "manageRoles") && this.allowed(actor, "editChannels") &&
      this.allowed(actor, "join", channel) && this.allowed(actor, "editChannels", channel);
  }

  // Channel tree

  /**
   * Checks that `parent` may hold channel `id`: no cycles and at most 16 levels deep.
   * When `current` is moving, returns it and every descendant.
   */
  validateChannelParent(id: string, parent: Channel | undefined, current?: Channel) {
    if (id === LOBBY && parent) fail("FORBIDDEN");
    if (parent?.temporary) fail("CONFLICT");
    let depth = 0;
    for (let ancestor = parent; ancestor; ancestor = ancestor.parentId ? this.catalog.find(ancestor.parentId) : undefined) {
      if (ancestor.id === id || ++depth >= 16) fail("CONFLICT");
    }
    if (!current || current.parentId === (parent?.id ?? null)) return [];
    const subtree: Channel[] = [];
    for (const candidate of this.catalog.values()) {
      let child = candidate;
      let descendantDepth = 0;
      while (child.parentId && child.id !== id) {
        child = this.catalog.find(child.parentId);
        descendantDepth++;
      }
      if (child.id === id) {
        if (depth + descendantDepth >= 16) fail("CONFLICT");
        subtree.push(candidate);
      }
    }
    return subtree;
  }

  /**
   * Moving a channel changes what it and its descendants inherit. The actor must be able to make every
   * access change the move causes, for each role it affects.
   */
  authorizeReparent(actor: Account, current: Channel, parent: Channel | undefined) {
    const previousParent = current.parentId ? this.catalog.find(current.parentId) : undefined;
    this.require(actor, "join", current);
    // Check visibility and edit access in each existing parent.
    for (const scope of [previousParent, parent]) {
      if (!scope) continue;
      this.require(actor, "join", scope);
      this.require(actor, "editChannels", scope);
    }
    const subtree = this.validateChannelParent(current.id, parent, current);
    if (actor.roles.includes(roleIds.Owner)) return;
    const moved = { ...current, parentId: parent?.id ?? null };
    const inheritedRoles = new Map<Permission, Set<Role>>();
    for (const root of [previousParent, parent]) {
      for (let ancestor = root; ancestor; ancestor = this.catalog.parentOf(ancestor)) {
        for (const key of this.overrides.get(ancestor.id)?.keys() ?? []) {
          const [role, permission] = key.split("/") as [Role, Permission];
          if (role === roleIds.Owner) continue;
          const held = inheritedRoles.get(permission) ?? new Set<Role>();
          held.add(role);
          inheritedRoles.set(permission, held);
        }
      }
    }

    for (const permission of inheritedChannelPermissions) {
      const candidates = inheritedRoles.get(permission);
      if (!candidates) continue;
      const checked = new Map<Channel, Set<Role>>();
      const authorizeChange = (held: Role[], changes: (scope: Channel) => boolean) => {
        for (const scope of subtree) {
          if (!changes(scope)) continue;
          const checkedRoles = checked.get(scope) ?? new Set<Role>();
          for (const role of held) {
            if (checkedRoles.has(role)) continue;
            this.requireRolePermissionChange(actor, role, permission);
            this.requireChannelRoleScope(actor, scope, role, permission);
            this.requireChannelRoleScope(actor, scope, role, permission, moved);
            checkedRoles.add(role);
          }
          checked.set(scope, checkedRoles);
        }
      };
      const allows: Role[] = [];
      const denies: Role[] = [];
      for (const role of candidates) {
        const held = [role];
        const before = this.channelOverride(held, permission, current);
        const after = this.channelOverride(held, permission, current, moved);
        if (before === true || after === true) allows.push(role);
        if (before === false || after === false) denies.push(role);
        if (before === after) continue;
        // An inherited deny can mask another role's server-wide grant.
        const global = this.grants.get(role)?.has(permission) ?? false;
        if (before !== false && after !== false && (before ?? global) === (after ?? global)) continue;
        authorizeChange(held, (scope) => this.channelOverride(held, permission, scope) !==
          this.channelOverride(held, permission, scope, moved));
      }

      // A combined decision that differs after a move has a witness of at most two roles:
      // the role granting access on one side and the role whose nearer deny blocks it on the other.
      for (const allow of allows) {
        for (const deny of denies) {
          if (allow === deny) continue;
          const held = [allow, deny];
          const changes = (scope: Channel) => this.rolesAllowed(held, permission, scope) !==
            this.rolesAllowed(held, permission, scope, moved);
          // Closer overrides in the moved subtree can shield the difference seen at its root.
          if (changes(current)) authorizeChange(held, changes);
        }
      }
    }
  }
}
