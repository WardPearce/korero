import { and, eq } from "drizzle-orm";
import { audit, channelPermissions, type Permission, type Role } from "../../database";
import { channelOverrides } from "../../database/schema";
import type { Account } from "../../modules/auth";
import type { httpBodies } from "../../protocol";
import { fail, ProtocolError } from "../../security/errors";
import { registrationGrants } from "../constants";
import type { Hub } from "../hub";
import type { Channel } from "../types";

type OverrideChange = { role: Role; permission: Permission; allow: boolean | null };

/** Per-channel role overrides: allowing or denying a permission for a role in one channel and its subtree. */
export class ChannelPermissions {
  constructor(private readonly hub: Hub) {}

  private get permissions() { return this.hub.permissions; }

  /** Lists each manageable role's override and inherited grant for every channel permission. */
  table(accountId: string, channelId: string) {
    const { hub, permissions } = this;
    const actor = hub.auth.account(accountId);
    const channel = hub.catalog.find(channelId);
    if (!permissions.canManageChannelPermissions(actor, channel)) fail("FORBIDDEN");
    const parent = channel.parentId ? hub.catalog.find(channel.parentId) : undefined;
    const listed = permissions.lowerRoles(actor).filter((role) => permissions.holdsServerGrants(actor, permissions.grantsOf(role)));
    return {
      editable: channelPermissions.filter((permission) => permissions.allowed(actor, permission) && permissions.allowed(actor, permission, channel)),
      roles: listed.map((id) => ({ id, name: permissions.nameOf(id)!, permissions: Object.fromEntries(channelPermissions.map((permission) => [permission, {
        allow: permissions.overrideOf(channel.id, id, permission), inherited: permissions.roleAllowed(id, permission, parent),
      }])) })),
    };
  }

  /** Applies override changes in order; each is authorised against the state the previous ones left. */
  update(accountId: string, channelId: string, { changes }: typeof httpBodies.channelPermissions.static) {
    const actor = this.hub.auth.account(accountId);
    const channel = this.hub.catalog.find(channelId);
    if (!this.permissions.canManageChannelPermissions(actor, channel)) fail("FORBIDDEN");
    try {
      for (const change of changes) this.override(actor, channel, change);
    } finally { this.hub.recheckAll(); }
    return this.table(accountId, channelId);
  }

  /** The `channel.override` WebSocket request: one change, then every connection is rechecked. */
  overrideOne(actor: Account, channelId: string, change: OverrideChange) {
    this.override(actor, this.hub.catalog.find(channelId), change);
    this.hub.recheckAll();
  }

  private override(actor: Account, channel: Channel, { role, permission, allow }: OverrideChange) {
    const { permissions } = this;
    permissions.require(actor, "editChannels");
    const previous = permissions.overrideOf(channel.id, role, permission);
    // Any change to the override reaches the descendants that inherit it, even when this role's own result stays the
    // same, because combined with other held roles an override can still decide the outcome.
    permissions.authorizeRolePermissionChange(actor, channel, role, permission, previous !== allow);
    if (role === this.hub.settings.defaultRole && allow && !registrationGrants.has(permission)) {
      throw new ProtocolError("CONFLICT", "Choose a different default role before granting elevated permissions to this role.");
    }
    if (previous === allow) return;
    this.hub.db.transaction((tx) => {
      if (allow === null) tx.delete(channelOverrides).where(and(eq(channelOverrides.channelId, channel.id),
        eq(channelOverrides.role, role), eq(channelOverrides.permission, permission))).run();
      else tx.insert(channelOverrides).values({ channelId: channel.id, role, permission, allow }).onConflictDoUpdate({
        target: [channelOverrides.channelId, channelOverrides.role, channelOverrides.permission], set: { allow },
      }).run();
      audit(tx, actor.id, "channel.permission_changed", channel.id, { channelName: channel.name, role, permission, allow });
    }, { behavior: "immediate" });
    permissions.setOverride(channel.id, role, permission, allow);
  }
}
