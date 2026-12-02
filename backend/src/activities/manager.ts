import { randomUUID } from "node:crypto";
import { fail, ProtocolError } from "../security/errors";
import type { RandomSource } from "./context";
import type { GameRegistry } from "./registry";
import { ActivitySession } from "./session";
import type { GameResult } from "./types";

export interface ActivityLimits {
  maxActivities: number;
  maxSpectators: number;
  /** Activities per voice channel. One for now; the rest of the system does not assume it. */
  perChannel: number;
  inactivityMs: number;
  graceMs: number;
}

export type CloseReason = "ended" | "empty" | "inactive" | "channelRemoved" | "disabled" | "shutdown" | "error";

export interface ActivityHooks {
  /** A session changed in a way participants or the channel tree should see. */
  changed(session: ActivitySession): void;
  closed(session: ActivitySession, reason: CloseReason, result?: GameResult): void;
  /** Whether this account may run the lobby, so ownership only passes to someone who can start the game. */
  canOrganise(session: ActivitySession, accountId: string): boolean;
}

/**
 * Every running activity on the server, kept in memory. Sessions hold the rules; the manager owns their lifetime:
 * creation limits, the per-session deadline timer, reconnection grace periods, idle cleanup and organiser handover.
 */
export class ActivityManager {
  private readonly sessions = new Map<string, ActivitySession>();
  private readonly byChannel = new Map<string, Set<ActivitySession>>();
  private readonly timers = new Map<string, ReturnType<typeof setTimeout>>();

  constructor(
    readonly registry: GameRegistry,
    readonly limits: ActivityLimits,
    private readonly hooks: ActivityHooks,
    private readonly clock: () => number = Date.now,
    private readonly random?: RandomSource,
  ) {}

  get size() { return this.sessions.size; }
  all() { return [...this.sessions.values()]; }
  get(id: string) { return this.sessions.get(id); }
  find(id: string) { return this.sessions.get(id) ?? fail("NOT_FOUND"); }
  inChannel(channelId: string) { return [...this.byChannel.get(channelId) ?? []]; }

  create(channelId: string, gameId: string, organiser: { accountId: string; displayName: string; connectionId: string }, settings: unknown) {
    const game = this.registry.get(gameId) ?? fail("NOT_FOUND");
    if (this.sessions.size >= this.limits.maxActivities) throw new ProtocolError("LIMIT", "The server is running as many activities as it allows.");
    if ((this.byChannel.get(channelId)?.size ?? 0) >= this.limits.perChannel) {
      throw new ProtocolError("CONFLICT", "This voice channel already has an activity.");
    }
    const now = this.clock();
    const session = new ActivitySession(randomUUID(), channelId, game, organiser.accountId, settings, now, this.random);
    session.join(organiser.accountId, organiser.displayName, organiser.connectionId, now);
    if (!session.capabilities.lobby) session.start(now);
    this.sessions.set(session.id, session);
    const inChannel = this.byChannel.get(channelId) ?? new Set();
    inChannel.add(session);
    this.byChannel.set(channelId, inChannel);
    this.schedule(session);
    this.hooks.changed(session);
    return session;
  }

  /**
   * Runs a change against a live session, then hands over the lobby if its organiser is gone, closes it when no
   * player remains, reschedules its timer and tells listeners. Changes are synchronous, so they never interleave.
   */
  mutate<T>(session: ActivitySession, change: (now: number) => T): T {
    if (this.sessions.get(session.id) !== session) fail("NOT_FOUND");
    const before = session.revision;
    const result = change(this.clock());
    if (this.sessions.get(session.id) !== session) return result;
    if (!session.activeSeats().length && (session.capabilities.competitive || !session.spectators.size)) {
      this.close(session, "empty");
      return result;
    }
    this.handOver(session);
    // A player who leaves mid-game forfeits it, and the activity closes rather than waiting in a finished state.
    if (session.phase === "finished" && session.result &&
        (session.result.reason === "forfeit" || session.result.reason === "abandoned")) {
      this.close(session, "ended", session.result);
      return result;
    }
    this.schedule(session);
    if (session.revision !== before) this.hooks.changed(session);
    return result;
  }

  close(session: ActivitySession, reason: CloseReason, result?: GameResult) {
    if (this.sessions.get(session.id) !== session) return;
    this.sessions.delete(session.id);
    const inChannel = this.byChannel.get(session.channelId);
    inChannel?.delete(session);
    if (!inChannel?.size) this.byChannel.delete(session.channelId);
    clearTimeout(this.timers.get(session.id));
    this.timers.delete(session.id);
    this.hooks.closed(session, reason, result);
  }

  closeChannel(channelId: string, reason: CloseReason) {
    for (const session of this.inChannel(channelId)) this.close(session, reason);
  }

  closeAll(reason: CloseReason) {
    for (const session of this.all()) this.close(session, reason);
  }

  /** Once a second: seats whose grace period ran out are given up, and idle activities close. */
  sweep() {
    const now = this.clock();
    for (const session of this.all()) {
      if (now - session.lastChangeAt >= this.limits.inactivityMs && !this.timers.has(session.id)) {
        this.close(session, "inactive");
        continue;
      }
      const expired = session.seats.filter((seat) => !seat.left && seat.awaySince !== null && now - seat.awaySince >= this.limits.graceMs);
      const expiredSpectators = [...session.spectators.values()].filter(({ awaySince }) => awaySince !== undefined && now - awaySince >= this.limits.graceMs);
      if (expired.length || expiredSpectators.length) this.mutate(session, (at) => {
        for (const seat of expired) session.leave(seat.accountId, at);
        for (const { connectionId } of expiredSpectators) session.unwatch(connectionId, at);
      });
    }
  }

  /** Gives the lobby to the next remaining player, preferring one who may start games. */
  private handOver(session: ActivitySession) {
    if (session.seatOf(session.organiserId) !== undefined) return;
    const candidates = session.activeSeats();
    const next = candidates.find((seat) => seat.awaySince === null && this.hooks.canOrganise(session, seat.accountId)) ??
      candidates.find((seat) => this.hooks.canOrganise(session, seat.accountId)) ?? candidates[0];
    if (next) session.organiserId = next.accountId;
  }

  /** Arms one timer per session for the game's next deadline. Turn-based games without clocks never tick. */
  private schedule(session: ActivitySession) {
    clearTimeout(this.timers.get(session.id));
    this.timers.delete(session.id);
    const deadline = session.deadline();
    if (deadline === null) return;
    const timer = setTimeout(() => {
      this.timers.delete(session.id);
      if (this.sessions.get(session.id) !== session) return;
      try { this.mutate(session, (now) => session.tick(now)); }
      catch (error) {
        console.error("Activity timer failed", error);
        this.close(session, "error");
      }
    }, Math.max(0, Math.min(deadline - this.clock(), 2 ** 31 - 1)) + 1);
    this.timers.set(session.id, timer);
  }
}
