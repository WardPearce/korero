import { audit, type Permission } from "../../database";
import { ActivityManager, type CloseReason } from "../../activities/manager";
import { bundledActivities, describeGame, GameRegistry } from "../../activities/registry";
import type { ActivitySession } from "../../activities/session";
import type { GameResult } from "../../activities/types";
import type { Account } from "../../modules/auth";
import { fail, ProtocolError, RateLimit } from "../../security/errors";
import { responseByteBudget } from "../constants";
import type { Hub, HubObserver } from "../hub";
import type { Channel, Peer, RequestPayload } from "../types";

/** Close codes after which a player is removed at once instead of being given time to reconnect. */
const removalCodes = new Set([4401, 4403]);
/** Spectators listed by name in a snapshot; the rest are only counted. */
const listedSpectators = 50;

/**
 * Game activities in voice channels: the protocol requests, who may do what, and keeping participants and the
 * channel tree informed. Games themselves run in {@link ActivityManager}; this service never contains game rules.
 *
 * Every request handler is synchronous between its permission checks and the change it makes, so concurrent requests
 * from different players are applied one at a time against the current state.
 */
export class Activities implements HubObserver {
  readonly manager: ActivityManager;
  readonly enabled: boolean;
  private readonly rate: RateLimit;
  private readonly drawingRate: RateLimit;
  private readonly signalRate: RateLimit;
  private readonly dataRate = new RateLimit(240);
  /** The summary last sent to the channel tree, so moves that do not change it are not broadcast to everyone. */
  private readonly published = new Map<string, string>();
  /** Connections that received each activity's last state, so those dropped from it can be told. */
  private readonly audiences = new Map<string, Set<string>>();

  constructor(private readonly hub: Hub) {
    const settings = hub.config.activities;
    this.enabled = settings.enabled;
    this.rate = new RateLimit(settings.actions_per_minute);
    this.drawingRate = new RateLimit(settings.board_actions_per_minute);
    this.signalRate = new RateLimit(settings.board_signals_per_minute);
    this.manager = new ActivityManager(GameRegistry.select(bundledActivities(settings), settings.games), {
      maxActivities: settings.max_activities, maxSpectators: settings.max_spectators, perChannel: 1,
      inactivityMs: settings.inactivity_minutes * 60_000, graceMs: settings.reconnect_grace_seconds * 1000,
    }, {
      changed: (session) => this.publish(session),
      closed: (session, reason, result) => this.closed(session, reason, result),
      canOrganise: (session, accountId) => this.accountAllowed(accountId, "startActivities", session.channelId),
    });
    hub.observers.push(this);
  }

  // Requests

  /** The games on offer and the activities in channels the caller can see. */
  list(peer: Peer) {
    return { games: this.games(), activities: this.visible(peer) };
  }

  create(peer: Peer, actor: Account, { channelId, gameId, settings }: RequestPayload<"activity.create">) {
    this.guard(actor, settings);
    const channel = this.voiceChannel(peer, channelId);
    this.require(actor, "startActivities", channel);
    this.require(actor, "joinActivities", channel);
    this.leaveFinished(actor.id);
    this.requireUnseated(actor.id);
    const session = this.manager.create(channel.id, gameId, { accountId: actor.id, displayName: actor.displayName, connectionId: peer.id }, settings);
    audit(this.hub.db, actor.id, "activity.created", channel.id, { channelName: channel.name, game: gameId });
    return this.detail(session, peer);
  }

  join(peer: Peer, actor: Account, activityId: string) {
    this.guard(actor);
    const session = this.manager.find(activityId);
    const channel = this.voiceChannel(peer, session.channelId);
    this.require(actor, "joinActivities", channel);
    if (session.seatOf(actor.id) === undefined) {
      this.leaveFinished(actor.id);
      this.requireUnseated(actor.id);
    }
    this.manager.mutate(session, (now) => session.join(actor.id, actor.displayName, peer.id, now));
    return this.detail(session, peer);
  }

  spectate(peer: Peer, actor: Account, activityId: string) {
    this.guard(actor);
    const session = this.manager.find(activityId);
    const channel = this.voiceChannel(peer, session.channelId);
    this.require(actor, "spectateActivities", channel);
    this.manager.mutate(session, (now) => session.spectate({ accountId: actor.id, displayName: actor.displayName, connectionId: peer.id },
      this.manager.limits.maxSpectators, now));
    return this.detail(session, peer);
  }

  /** Leaving gives up a seat for good (a forfeit during play) or stops watching. It never leaves voice. */
  leave(peer: Peer, actor: Account, activityId: string) {
    const session = this.manager.find(activityId);
    if (!session.isParticipant(actor.id)) return;
    // A finished game is over: the first player to leave closes the table for everyone.
    if (session.phase === "finished" && session.seatOf(actor.id) !== undefined) {
      this.manager.close(session, "ended");
      return;
    }
    this.manager.mutate(session, (now) => session.leave(actor.id, now));
  }

  configure(peer: Peer, actor: Account, { activityId, settings }: RequestPayload<"activity.configure">) {
    this.guard(actor, settings);
    const session = this.organised(peer, actor, activityId);
    this.manager.mutate(session, (now) => session.configure(settings, now));
  }

  ready(peer: Peer, actor: Account, { activityId, ready }: RequestPayload<"activity.ready">) {
    this.guard(actor);
    const session = this.playing(peer, actor, activityId);
    this.manager.mutate(session, (now) => session.setReady(actor.id, ready, now));
  }

  start(peer: Peer, actor: Account, activityId: string) {
    this.guard(actor);
    const session = this.organised(peer, actor, activityId);
    this.manager.mutate(session, (now) => session.start(now));
    audit(this.hub.db, actor.id, "activity.started", session.channelId, { game: session.game.id });
  }

  action(peer: Peer, actor: Account, { activityId, revision, actionId, action }: RequestPayload<"activity.action">) {
    const session = this.playing(peer, actor, activityId);
    const merged = session.capabilities.concurrency === "merge";
    this.guard(actor, action, merged ? this.drawingRate : this.rate,
      merged ? this.hub.config.activities.board_action_bytes : this.hub.config.activities.max_action_bytes);
    const channel = this.hub.catalog.find(session.channelId);
    const administer = session.organiserId === actor.id && this.peerAllowed(peer, "startActivities", channel);
    const applied = this.manager.mutate(session, (now) => session.act(actor.id, peer.id, revision, actionId, action, now, administer));
    return { revision: applied, ...(merged && applied === session.revision ? { events: session.events } : {}) };
  }

  data(peer: Peer, actor: Account, { activityId, revision, offset }: RequestPayload<"activity.data.get">) {
    this.dataRate.take(actor.id);
    const session = this.manager.find(activityId);
    this.voiceChannel(peer, session.channelId);
    if (!this.audience(session).includes(peer)) fail("FORBIDDEN");
    if (!session.game.readData) fail("NOT_FOUND");
    return session.game.readData(session.state, revision, offset);
  }

  signal(peer: Peer, actor: Account, { activityId, signal }: RequestPayload<"activity.signal">) {
    const session = this.playing(peer, actor, activityId);
    this.guard(actor, signal, this.signalRate, 2048);
    const data = session.signal(signal);
    for (const target of this.audience(session)) {
      if (target !== peer) this.hub.connections.event(target, "activity.signal", { activityId, accountId: actor.id, data });
    }
  }

  state(peer: Peer, actor: Account, activityId: string) {
    const session = this.manager.find(activityId);
    this.voiceChannel(peer, session.channelId);
    if (!session.isParticipant(actor.id)) fail("FORBIDDEN");
    return this.detail(session, peer);
  }

  /** Back to the lobby with the same table. Starting the next game still needs an organiser who may start games. */
  rematch(peer: Peer, actor: Account, activityId: string) {
    this.guard(actor);
    const session = this.playing(peer, actor, activityId);
    this.manager.mutate(session, (now) => session.rematch(now));
  }

  /** Organisers may end their own activity; members who manage activities may end any in the channel. */
  end(peer: Peer, actor: Account, activityId: string) {
    const session = this.manager.find(activityId);
    const channel = this.hub.catalog.find(session.channelId);
    const permissions = this.hub.permissions;
    const manages = permissions.allowed(actor, "manageActivities") && permissions.allowed(actor, "manageActivities", channel) &&
      this.hub.canJoin(peer, channel);
    const organises = session.organiserId === actor.id && permissions.allowed(actor, "startActivities", channel);
    if (!manages && !organises) fail("FORBIDDEN");
    audit(this.hub.db, actor.id, "activity.ended", channel.id, { channelName: channel.name, game: session.game.id });
    this.manager.close(session, "ended");
  }

  // Hub events

  voiceJoined(peer: Peer, channel: Channel) {
    // A player coming back to the channel takes their seat again, if they still may play.
    for (const session of this.manager.inChannel(channel.id)) {
      const seat = session.seatOf(peer.account!.id);
      if (seat !== undefined && session.seats[seat]!.awaySince !== null && this.peerAllowed(peer, "joinActivities", channel)) {
        this.manager.mutate(session, (now) => session.rebind(seat, peer.id, now));
      } else if (!session.capabilities.competitive && this.peerAllowed(peer, "spectateActivities", channel) &&
        [...session.spectators.values()].some(({ accountId, awaySince }) => accountId === peer.account!.id && awaySince !== undefined)) {
        this.manager.mutate(session, (now) => session.spectate({ accountId: peer.account!.id, displayName: peer.account!.displayName,
          connectionId: peer.id }, this.manager.limits.maxSpectators, now));
      }
    }
  }

  voiceLeft(peer: Peer, channelId: string) {
    for (const session of this.manager.inChannel(channelId)) {
      const seat = session.seats.findIndex((entry) => entry.connectionId === peer.id && !entry.left);
      if (seat >= 0) this.manager.mutate(session, (now) => session.away(seat, now));
      if (session.spectators.has(peer.id)) this.manager.mutate(session, (now) => {
        if (session.capabilities.competitive) session.unwatch(peer.id, now);
        else session.spectatorAway(peer.id, now);
      });
    }
  }

  /** Kicked or banned players lose their seats straight away; anyone else keeps theirs for the grace period. */
  disconnected(peer: Peer, code?: number) {
    if (!code || !removalCodes.has(code) || !peer.account) return;
    const accountId = peer.account.id;
    if (this.hub.connections.online.has(accountId)) return;
    for (const session of this.manager.all()) {
      if (session.isParticipant(accountId)) this.manager.mutate(session, (now) => session.leave(accountId, now));
    }
  }

  channelRemoved(channelId: string) {
    this.manager.closeChannel(channelId, "channelRemoved");
  }

  /** Removes players and spectators who may no longer take part. Losing only `startActivities` keeps a player seated. */
  accessChanged() {
    for (const session of this.manager.all()) {
      const channel = this.hub.catalog.get(session.channelId);
      if (!channel) continue;
      const removed = session.activeSeats().filter((seat) => !this.accountAllowed(seat.accountId, "joinActivities", channel.id));
      const unwatched = [...session.spectators.values()].filter((spectator) => {
        if (spectator.awaySince !== undefined) return !this.accountAllowed(spectator.accountId, "spectateActivities", channel.id);
        const peer = this.hub.connections.connected.get(spectator.connectionId);
        return !peer || !this.peerAllowed(peer, "spectateActivities", channel);
      });
      const organiserLost = !this.accountAllowed(session.organiserId, "startActivities", channel.id);
      const successor = organiserLost ? session.activeSeats().find((seat) => seat.accountId !== session.organiserId &&
        !removed.includes(seat) && this.accountAllowed(seat.accountId, "startActivities", channel.id)) : undefined;
      if (!removed.length && !unwatched.length && !successor) continue;
      this.manager.mutate(session, (now) => {
        for (const seat of removed) session.leave(seat.accountId, now);
        for (const spectator of unwatched) session.unwatch(spectator.connectionId, now);
        if (successor && session.seatOf(successor.accountId) !== undefined) {
          session.organiserId = successor.accountId;
          session.revision++;
        }
      });
    }
  }

  /** Runs once a second from the realtime sweep. */
  sweep() {
    this.manager.sweep();
  }

  close() {
    this.manager.closeAll("shutdown");
  }

  // Snapshot data

  games() {
    return this.enabled ? this.manager.registry.list().map(describeGame) : [];
  }

  /** Lightweight summaries of the activities in channels this connection can see. Never includes game state. */
  visible(peer: Peer) {
    if (!this.enabled) return [];
    return this.manager.all().filter((session) => {
      const channel = this.hub.catalog.get(session.channelId);
      return channel && this.hub.canJoin(peer, channel);
    }).map((session) => this.summary(session));
  }

  snapshot(peer: Peer) {
    return this.enabled ? { activities: this.visible(peer), activityGames: this.games() } : {};
  }

  /** What the caller may do with activities in a channel, for the channel's snapshot entry. */
  channelSnapshot(peer: Peer, channel: Channel) {
    if (!this.enabled) return {};
    return { canStartActivities: this.peerAllowed(peer, "startActivities", channel) && this.peerAllowed(peer, "joinActivities", channel),
      canJoinActivities: this.peerAllowed(peer, "joinActivities", channel),
      canSpectateActivities: this.peerAllowed(peer, "spectateActivities", channel),
      canManageActivities: this.peerAllowed(peer, "manageActivities", channel) && this.hub.permissions.allowed(peer.account!, "manageActivities") };
  }

  summary(session: ActivitySession) {
    return { id: session.id, channelId: session.channelId, gameId: session.game.id, phase: session.phase, organiserId: session.organiserId,
      players: session.activeSeats().map(({ accountId, displayName, awaySince }) => ({ accountId, displayName, away: awaySince !== null })),
      competitive: session.capabilities.competitive, lateJoin: session.capabilities.lateJoin,
      maxPlayers: session.game.maxPlayers, spectatorCount: [...session.spectators.values()].filter(({ awaySince }) => awaySince === undefined).length, createdAt: session.createdAt };
  }

  // Internals

  /** The full activity as one connection may see it, with the game projected for its seat or as a spectator. */
  private detail(session: ActivitySession, peer: Peer) {
    const account = peer.account!;
    const channel = this.hub.catalog.find(session.channelId);
    const seat = session.seatOf(account.id);
    const spectating = session.spectators.has(peer.id);
    const controlling = seat !== undefined && session.seats[seat]!.connectionId === peer.id;
    const view = seat !== undefined ? session.view({ kind: "player", seat }) : spectating ? session.view({ kind: "spectator" }) : null;
    const organiser = session.organiserId === account.id;
    const mayStart = this.peerAllowed(peer, "startActivities", channel);
    const spectators = [...session.spectators.values()].filter(({ awaySince }) => awaySince === undefined);
    return {
      id: session.id, channelId: session.channelId, gameId: session.game.id, gameVersion: session.game.version, phase: session.phase,
      revision: session.revision, stateRevision: session.stateRevision, organiserId: session.organiserId, settings: session.settings,
      players: session.seats.map(({ accountId, displayName, ready, awaySince, left }, index) => ({ seat: index, accountId, displayName, ready,
        away: awaySince !== null, awayUntil: awaySince === null ? null : awaySince + this.manager.limits.graceMs, left })),
      spectators: spectators.slice(0, listedSpectators).map(({ accountId, displayName }) => ({ accountId, displayName })),
      spectatorCount: spectators.length,
      you: { seat: seat ?? null, spectator: spectating, controlling },
      view, result: session.result, events: session.events, serverTime: Date.now(),
      createdAt: session.createdAt, startedAt: session.startedAt, games: session.games,
      startBlocker: session.startBlocker(),
      permissions: {
        administer: organiser && mayStart && controlling,
        configure: organiser && mayStart && session.phase === "lobby",
        start: organiser && mayStart && session.phase === "lobby" && session.startBlocker() === null,
        rematch: seat !== undefined && session.phase === "finished",
        join: seat === undefined && session.canJoin && session.seats.length < session.game.maxPlayers &&
          this.peerAllowed(peer, "joinActivities", channel),
        spectate: !spectating && session.game.metadata.spectators && this.peerAllowed(peer, "spectateActivities", channel) &&
          (seat === undefined || session.phase === "lobby"),
        end: (organiser && mayStart) || (this.peerAllowed(peer, "manageActivities", channel) && this.hub.permissions.allowed(account, "manageActivities")),
      },
    };
  }

  /** Tells the channel tree about summary changes, and every participant about the new state. */
  private publish(session: ActivitySession) {
    const summary = this.summary(session);
    const text = JSON.stringify(summary);
    if (this.published.get(session.id) !== text) {
      const created = !this.published.has(session.id);
      this.published.set(session.id, text);
      this.hub.broadcastVisible(session.channelId, created ? "activity.created" : "activity.updated", summary);
    }
    const audience = this.audience(session);
    const current = new Set(audience.map(({ id }) => id));
    for (const id of this.audiences.get(session.id) ?? []) {
      const peer = this.hub.connections.connected.get(id);
      if (!current.has(id) && peer) this.hub.connections.event(peer, "activity.left", { activityId: session.id });
    }
    this.audiences.set(session.id, current);
    for (const peer of audience) {
      const detail = this.detail(session, peer);
      if (Buffer.byteLength(JSON.stringify(detail)) > responseByteBudget) {
        console.error("Activity state exceeded the size limit", session.game.id);
        this.manager.close(session, "error");
        return;
      }
      this.hub.connections.event(peer, "activity.state", detail);
      if (session.events.some(({ type }) => type === "finished")) {
        this.hub.connections.event(peer, "activity.finished", { activityId: session.id, result: session.result });
      }
    }
  }

  private closed(session: ActivitySession, reason: CloseReason, result?: GameResult) {
    this.published.delete(session.id);
    const payload = { activityId: session.id, channelId: session.channelId, reason };
    const audience = new Set([...this.audiences.get(session.id) ?? [], ...this.audience(session).map(({ id }) => id)]);
    this.audiences.delete(session.id);
    for (const id of audience) {
      const peer = this.hub.connections.connected.get(id);
      if (!peer) continue;
      if (result) this.hub.connections.event(peer, "activity.finished", { activityId: session.id, result });
      this.hub.connections.event(peer, "activity.closed", result ? { ...payload, result } : payload);
    }
    this.hub.broadcastVisible(session.channelId, "activity.closed", payload, audience);
  }

  /** Connections that receive full state: each seat's controlling connection and every spectator. */
  private audience(session: ActivitySession) {
    const ids = new Set([...session.seats.flatMap(({ connectionId, left }) => connectionId && !left ? [connectionId] : []),
      ...[...session.spectators.values()].flatMap(({ connectionId, awaySince }) => awaySince === undefined ? [connectionId] : [])]);
    return [...ids].flatMap((id) => {
      const peer = this.hub.connections.connected.get(id);
      return peer && !peer.closed ? [peer] : [];
    });
  }

  /** Activities need to be on, a request rate within limits, and untrusted settings or actions within the size limit. */
  private guard(actor: Account, payload?: unknown, rate = this.rate, maxBytes = this.hub.config.activities.max_action_bytes) {
    if (!this.enabled) throw new ProtocolError("UNAVAILABLE", "Activities are turned off on this server.");
    rate.take(actor.id);
    if (payload !== undefined && Buffer.byteLength(JSON.stringify(payload)) > maxBytes) fail("INVALID_REQUEST");
  }

  /** The caller's own voice channel, which must be `channelId`: activities are only for people in the call. */
  private voiceChannel(peer: Peer, channelId: string) {
    const channel = this.hub.catalog.find(channelId);
    if (peer.channelId !== channel.id || !this.hub.canJoin(peer, channel)) {
      throw new ProtocolError("FORBIDDEN", "Join the voice channel to take part in its activity.");
    }
    return channel;
  }

  private require(actor: Account, permission: Permission, channel: Channel) {
    if (!this.hub.permissions.allowed(actor, permission, channel)) fail("FORBIDDEN");
  }

  private peerAllowed(peer: Peer, permission: Permission, channel: Channel) {
    return this.hub.canJoin(peer, channel) && this.hub.permissions.allowed(peer.account!, permission, channel);
  }

  /** Checks an account that may be offline, using its current roles. */
  private accountAllowed(accountId: string, permission: Permission, channelId: string) {
    const channel = this.hub.catalog.get(channelId);
    if (!channel) return false;
    const online = this.hub.connections.online.get(accountId);
    const account = online?.size ? online.values().next().value!.account! : this.hub.auth.account(accountId);
    return this.hub.permissions.allowed(account, "join", channel) && this.hub.permissions.allowed(account, permission, channel);
  }

  /** A seated player in their voice channel, controlling the seat from this connection. */
  private playing(peer: Peer, actor: Account, activityId: string) {
    const session = this.manager.find(activityId);
    const channel = this.voiceChannel(peer, session.channelId);
    this.require(actor, "joinActivities", channel);
    const seat = session.seatOf(actor.id);
    if (seat === undefined) throw new ProtocolError("FORBIDDEN", "Only players can do that.");
    if (session.seats[seat]!.connectionId !== peer.id) throw new ProtocolError("CONFLICT", "This seat is controlled by another of your devices.");
    return session;
  }

  /** The organiser, who must currently be allowed to start activities in the channel. */
  private organised(peer: Peer, actor: Account, activityId: string) {
    const session = this.manager.find(activityId);
    const channel = this.voiceChannel(peer, session.channelId);
    if (session.organiserId !== actor.id) throw new ProtocolError("FORBIDDEN", "Only the organiser can do that.");
    this.require(actor, "startActivities", channel);
    return session;
  }

  /** One seat per account at a time, across the server. */
  private requireUnseated(accountId: string) {
    if (this.manager.all().some((session) => session.seatOf(accountId) !== undefined)) {
      throw new ProtocolError("CONFLICT", "You are already playing in another activity.");
    }
  }

  /** Seats at finished games are released when the player moves on to another one. */
  private leaveFinished(accountId: string) {
    for (const session of this.manager.all()) {
      if (session.phase === "finished" && session.seatOf(accountId) !== undefined) this.manager.mutate(session, (now) => session.leave(accountId, now));
    }
  }
}
