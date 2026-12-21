import { eq } from "drizzle-orm";
import { randomUUID } from "node:crypto";
import { audit, LOBBY } from "../../database";
import { channels } from "../../database/schema";
import type { Account } from "../../modules/auth";
import type { httpBodies } from "../../protocol";
import { fail, ProtocolError, RateLimit } from "../../security/errors";
import { compareChannels } from "../catalog";
import { channelPasswordOptions } from "../constants";
import type { Hub } from "../hub";
import { snapshot } from "../snapshot";
import type { Channel, ChannelChange, Peer, RequestPayload } from "../types";

/** Creating, editing, ordering, deleting and joining channels. */
export class Channels {
  private readonly joinRate: RateLimit;

  constructor(private readonly hub: Hub) {
    this.joinRate = new RateLimit(hub.config.limits.channel_joins_per_minute);
  }

  private get catalog() { return this.hub.catalog; }
  private get permissions() { return this.hub.permissions; }

  async join(peer: Peer, actor: Account, { channelId, password }: RequestPayload<"channel.join">) {
    this.joinRate.take(actor.id);
    const channel = this.catalog.find(channelId);
    this.permissions.require(actor, "join", channel);
    // A password is entered once per account, and changing it asks for the new one. Some roles may bypass it.
    const checkPassword = peer.channelId !== channelId && !this.hub.mayEnterWithoutPassword(actor, channel);
    if (checkPassword && (!password || !await this.hub.password(actor.id, () => Bun.password.verify(password, channel.passwordHash!)))) {
      throw new ProtocolError("FORBIDDEN", "Incorrect channel password.");
    }
    // Checking the password yields, so confirm nothing changed meanwhile.
    const current = this.hub.verify(peer);
    if (this.catalog.find(channelId) !== channel) fail("CONFLICT");
    this.permissions.require(current, "join", channel);
    this.hub.join(peer, channel);
    if (checkPassword) this.hub.recordChannelPassword(current.id, channel);
    return snapshot(this.hub, peer);
  }

  leave(peer: Peer) {
    this.hub.leave(peer);
    return snapshot(this.hub, peer);
  }

  /** Handles both `channel.create` and `channel.edit`. */
  async save(peer: Peer, payload: ChannelChange) {
    const { hub, catalog, permissions } = this;
    const id = "channelId" in payload ? payload.channelId : randomUUID();
    const current = "channelId" in payload ? catalog.find(id) : undefined;
    const permission = current ? "editChannels" : "createChannels";
    // Hashing a password yields, so this runs again afterwards against the state at that point.
    const authorize = () => {
      const actor = hub.verify(peer);
      if (current && catalog.find(current.id) !== current) fail("CONFLICT");
      const parentId = payload.parentId !== undefined ? payload.parentId : current?.parentId ?? null;
      const parent = parentId ? catalog.find(parentId) : undefined;
      permissions.require(actor, permission, current ?? parent);
      if (current?.id === LOBBY && (payload.password || payload.capacity !== undefined && payload.capacity !== null)) fail("FORBIDDEN");
      if (!current && catalog.size >= hub.config.limits.max_channels) fail("LIMIT");
      if (current && current.parentId !== parentId) permissions.authorizeReparent(actor, current, parent);
      else permissions.validateChannelParent(id, parent);
      return { actor, parentId };
    };
    authorize();
    const image = payload.backgroundImageUrl;
    const backgroundImageUrl = image === undefined ? current?.backgroundImageUrl ?? null : image === null ? null : hub.settings.imageUrl(image);
    const icon = payload.icon === undefined ? current?.icon ?? null : payload.icon?.trim() || null;
    const passwordHash = payload.password === undefined ? current?.passwordHash ?? null : payload.password === null ? null :
      await hub.password(peer.account!.id, () => Bun.password.hash(payload.password!, channelPasswordOptions));
    const { actor, parentId } = authorize();
    if (payload.audioBitrate !== undefined) permissions.require(actor, "manageSettings");
    const channel: Channel = {
      id, parentId, name: payload.name?.trim() ?? current!.name, description: payload.description ?? current?.description ?? "",
      position: payload.position ?? current?.position ?? 0, capacity: payload.capacity !== undefined ? payload.capacity : current?.capacity ?? null,
      temporary: "temporary" in payload ? !!payload.temporary : current?.temporary ?? false, passwordHash, backgroundImageUrl, icon,
      audioBitrate: payload.audioBitrate !== undefined ? payload.audioBitrate : current?.audioBitrate ?? null,
      neededTalkPower: payload.neededTalkPower ?? current?.neededTalkPower ?? 0,
      e2ee: current ? current.e2ee : !!("e2ee" in payload && payload.e2ee),
    };
    if (channel.temporary && !current) permissions.require(actor, "join", channel);
    hub.db.transaction((tx) => {
      tx.insert(channels).values(channel).onConflictDoUpdate({ target: channels.id, set: channel }).run();
      audit(tx, actor.id, current ? "channel.edited" : "channel.created", id, { channelName: channel.name });
    }, { behavior: "immediate" });
    catalog.set(id, channel);
    permissions.channelsChanged();
    // Whoever creates a temporary channel joins it straight away; it is removed when the last member leaves.
    if (channel.temporary && !current) {
      try { hub.join(peer, channel); } catch (error) { hub.removeChannel(id); throw error; }
    }
    hub.recheckAll();
    return { channelId: id, state: snapshot(hub, peer) };
  }

  delete(actor: Account, channelId: string) {
    const channel = this.catalog.find(channelId);
    this.permissions.require(actor, "removeChannels", channel);
    if (channel.id === LOBBY || this.catalog.hasChildren(channel.id)) fail("CONFLICT");
    this.hub.removeChannel(channel.id, actor.id);
  }

  /** Moves a channel before, after or inside another. Ordering requires edit access and visibility in both channels. */
  reorder(accountId: string, { channelId, targetId, placement, parentId: expectedParentId }: typeof httpBodies.channelOrder.static) {
    const { hub, catalog, permissions } = this;
    const actor = hub.auth.account(accountId);
    const source = catalog.find(channelId);
    const target = catalog.find(targetId);
    permissions.require(actor, "join", source);
    permissions.require(actor, "join", target);
    permissions.require(actor, "editChannels", source);
    permissions.require(actor, "editChannels", target);
    const parentId = placement === "inside" ? target.id : target.parentId;
    if (expectedParentId !== undefined && expectedParentId !== parentId) fail("CONFLICT");
    if (placement !== "inside" && expectedParentId === undefined && source.parentId !== parentId) fail("CONFLICT");
    if (placement === "inside" && source === target) fail("CONFLICT");
    if (source === target) return {};
    const reparenting = source.parentId !== parentId;
    if (reparenting) permissions.authorizeReparent(actor, source, parentId ? catalog.find(parentId) : undefined);
    const siblings = [...catalog.values()].filter((channel) => channel.parentId === parentId && channel !== source)
      .sort(compareChannels);
    const index = placement === "inside" ? siblings.length : siblings.indexOf(target) + (placement === "after" ? 1 : 0);
    siblings.splice(index, 0, source);
    const changes = siblings.flatMap((channel, position) =>
      channel.position === position && channel.parentId === parentId ? [] : [{ ...channel, position, parentId }]);
    if (!changes.length) return {};
    hub.db.transaction((tx) => {
      for (const { id, position, parentId } of changes) tx.update(channels).set({ position, parentId }).where(eq(channels.id, id)).run();
      audit(tx, actor.id, "channel.reordered", source.id, { channelName: source.name, placement, relativeTo: target.name });
    }, { behavior: "immediate" });
    for (const channel of changes) catalog.set(channel.id, channel);
    permissions.channelsChanged();
    if (reparenting) hub.recheckAll();
    else hub.connections.invalidateAll();
    return {};
  }
}
