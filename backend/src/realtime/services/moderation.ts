import { eq } from "drizzle-orm";
import { audit, roleIds } from "../../database";
import { deleteSentMessages, removeReleasedAccounts } from "../../modules/account-removal";
import { bans, hearingRestrictions, speakingRestrictions } from "../../database/schema";
import type { Account } from "../../modules/auth";
import { fail, ProtocolError } from "../../security/errors";
import { kickSeconds } from "../constants";
import type { Hub } from "../hub";
import type { Peer, RequestPayload } from "../types";

/**
 * Moving, muting, deafening, kicking and banning other people. Moderators only act on those ranked below them.
 * Kicking or banning someone also deletes their messages.
 */
export class Moderation {
  /** Accounts kicked recently, with when they may reconnect. */
  private readonly kicked = new Map<string, number>();

  constructor(private readonly hub: Hub) {}

  private get permissions() { return this.hub.permissions; }

  /** Kicked accounts must wait a short while before reconnecting. */
  isKicked(accountId: string) {
    return (this.kicked.get(accountId) ?? 0) > Date.now();
  }

  prune(now: number) {
    for (const [accountId, until] of this.kicked) if (until <= now) this.kicked.delete(accountId);
  }

  /**
   * Moves connections into a channel. The mover must be allowed to join it themselves and, when it has a
   * password, must have entered it or may bypass it; the targets need neither. Someone moved where they may not join or speak
   * is placed there behind a server mute instead.
   */
  move(actor: Account, payload: RequestPayload<"channel.move">) {
    const { hub, permissions } = this;
    const ids = "connectionIds" in payload ? new Set(payload.connectionIds) : [payload.connectionId];
    const targets = Array.from(ids, (id) => hub.connections.find(id));
    const channel = hub.catalog.find(payload.channelId);
    permissions.require(actor, "move", channel);
    permissions.require(actor, "join", channel);
    if (!hub.mayEnterWithoutPassword(actor, channel)) {
      throw new ProtocolError("FORBIDDEN", "Join the channel with its password before moving others into it.");
    }
    for (const target of targets) {
      if (target.channelId) permissions.require(actor, "move", hub.joinedChannel(target));
      permissions.requireMovable(actor, target.account!);
    }
    if (channel.e2ee && targets.some((target) => !target.voiceE2ee)) fail("E2EE_UNSUPPORTED");
    hub.requireChannelCapacity(channel, targets.filter((target) => target.channelId !== channel.id).length);
    for (const target of targets) {
      if (target.channelId !== channel.id) {
        hub.join(target, channel);
        if (!permissions.allowed(target.account!, "join", channel) || !permissions.allowed(target.account!, "speak", channel)) {
          target.placedChannelId = channel.id;
          target.placementMuted = true;
          hub.media.stopSending(target.id);
          hub.memberChanged(target);
        }
        audit(hub.db, actor.id, "channel.moved", target.account!.id, { channelId: channel.id, channelName: channel.name });
      }
      hub.connections.event(target, "channel.changed", { channelId: channel.id });
    }
  }

  markAfk(actor: Account, connectionId: string) {
    const target = this.voiceTarget(actor, connectionId);
    if (!target.afk) {
      audit(this.hub.db, actor.id, "account.marked_afk", target.account!.id, { connectionId: target.id });
      this.hub.markAfk(target);
    }
  }

  /**
   * Server mutes and deafens apply to every connection of the account and persist across reconnects.
   * Only someone ranked at least as high as whoever applied one may lift or replace it.
   */
  restrict(actor: Account, connectionId: string, kind: "mute" | "deafen", restricted: boolean) {
    const { hub } = this;
    const target = this.voiceTarget(actor, connectionId);
    const accountId = target.account!.id;
    const deafen = kind === "deafen";
    const table = deafen ? hearingRestrictions : speakingRestrictions;
    const action = deafen ? (restricted ? "account.deafened" : "account.undeafened")
      : (restricted ? "account.muted" : "account.unmuted");
    hub.db.transaction((tx) => {
      const existing = tx.select({ actorId: table.actorId }).from(table).where(eq(table.accountId, accountId)).get();
      // Anyone allowed to mute may replace a restriction whose actor was deleted.
      if (existing?.actorId && !actor.roles.includes(roleIds.Owner) &&
          this.permissions.effectiveRank(actor) < this.permissions.effectiveRank(hub.auth.account(existing.actorId))) fail("FORBIDDEN");
      if (restricted) tx.insert(table).values({ accountId, actorId: actor.id })
        .onConflictDoUpdate({ target: table.accountId, set: { actorId: actor.id } }).run();
      else tx.delete(table).where(eq(table.accountId, accountId)).run();
      audit(tx, actor.id, action, accountId);
    }, { behavior: "immediate" });
    for (const connection of hub.connections.ofAccount(accountId)) {
      if (deafen) connection.adminDeafened = restricted;
      else {
        connection.adminMuted = restricted;
        if (!restricted) connection.placementMuted = false;
      }
      if (restricted) {
        hub.media.stopSending(connection.id);
        if (deafen) hub.media.stopReceiving(connection.id);
      }
      hub.memberChanged(connection);
    }
  }

  kick(actor: Account, accountId: string) {
    this.permissions.require(actor, "kick");
    this.permissions.requireSubordinate(actor, this.hub.auth.account(accountId));
    this.hub.db.transaction((tx) => {
      deleteSentMessages(tx, accountId);
      audit(tx, actor.id, "moderation.kick", accountId);
    }, { behavior: "immediate" });
    // A short cooldown stops the client from reconnecting straight away.
    this.kicked.set(accountId, Date.now() + kickSeconds * 1000);
    for (const target of this.hub.connections.ofAccount(accountId)) this.hub.disconnect(target, 4403, "Kicked");
    this.hub.messagesPurged(accountId);
  }

  /** Bans last until `expiresInSeconds` passes, or indefinitely without it. */
  ban(actor: Account, accountId: string, expiresInSeconds?: number) {
    this.requireBannable(actor, accountId);
    this.hub.auth.ban(actor.id, accountId, expiresInSeconds ? Date.now() + expiresInSeconds * 1000 : null);
    this.hub.messagesPurged(accountId);
  }

  unban(actor: Account, accountId: string) {
    this.requireBannable(actor, accountId);
    this.hub.db.transaction((tx) => {
      tx.delete(bans).where(eq(bans.accountId, accountId)).run();
      audit(tx, actor.id, "moderation.unban", accountId);
      // An account deleted while banned has nothing left to return to.
      removeReleasedAccounts(tx, [accountId]);
    }, { behavior: "immediate" });
  }

  private requireBannable(actor: Account, accountId: string) {
    this.permissions.require(actor, "ban");
    if (!this.permissions.canBan(actor, this.hub.auth.account(accountId))) fail("FORBIDDEN");
  }

  /** A connection in a voice channel that the actor may mute there. */
  private voiceTarget(actor: Account, connectionId: string): Peer {
    const target = this.hub.connections.find(connectionId);
    const channel = this.hub.joinedChannel(target);
    this.permissions.require(actor, "mute");
    this.permissions.require(actor, "mute", channel);
    this.permissions.requireSubordinate(actor, target.account!);
    return target;
  }
}
