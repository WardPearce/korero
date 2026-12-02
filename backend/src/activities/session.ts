import { fail, ProtocolError } from "../security/errors";
import { createContext, type RandomSource } from "./context";
import { gameCapabilities, GamePayloadError, GameRuleError, type ActivityAccess, type AnyGameDefinition, type GameEvent, type GamePlayer, type GameResult, type GameViewer,
  type PreviousGame } from "./types";

export type ActivityPhase = "lobby" | "playing" | "finished";

/** A seat belongs to an account; the connection that controls it can change when the player reconnects. */
export interface Seat {
  accountId: string;
  displayName: string;
  ready: boolean;
  /** The connection allowed to act for this seat, or null while the player is away. */
  connectionId: string | null;
  /** When the player dropped out, for the reconnection grace period. */
  awaySince: number | null;
  /** Left during play. The seat stays so results still refer to it, and is dropped before the next game. */
  left: boolean;
}

export interface Spectator { accountId: string; displayName: string; connectionId: string; awaySince?: number }

/** Actions remembered per activity, so a retried action is answered without running twice. */
const rememberedActions = 64;

/**
 * One activity: its lobby, seats, spectators and the running game. Every method runs synchronously, so each
 * request applies atomically and requests from different players are processed one after another.
 */
export class ActivitySession {
  phase: ActivityPhase = "lobby";
  seats: Seat[] = [];
  readonly spectators = new Map<string, Spectator>();
  settings: unknown;
  state: unknown = null;
  result: GameResult | null = null;
  /** Increases with every change anyone can see, so clients can order the snapshots they receive. */
  revision = 1;
  /** The revision at which the game state last changed. Actions name it so a move made against an old board is rejected. */
  stateRevision = 0;
  /** Events produced by the change to `revision`. */
  events: GameEvent[] = [];
  lastChangeAt: number;
  startedAt: number | null = null;
  /** Games finished at this table, counting from zero. */
  games = 0;
  private previous: PreviousGame<unknown> | undefined;
  private readonly actions = new Map<string, number>();

  constructor(
    readonly id: string,
    readonly channelId: string,
    readonly game: AnyGameDefinition,
    public organiserId: string,
    settings: unknown,
    readonly createdAt: number,
    private readonly random?: RandomSource,
  ) {
    this.settings = this.validSettings(settings);
    this.lastChangeAt = createdAt;
  }

  get capabilities() { return this.game.capabilities ?? gameCapabilities; }

  private access(administer = false): ActivityAccess {
    const controller = this.seats.find((seat) => !seat.left && seat.accountId === this.organiserId && seat.connectionId) ??
      this.seats.find((seat) => !seat.left && seat.connectionId);
    return { organiserId: this.organiserId, controllerId: controller?.accountId ?? this.organiserId, administer };
  }

  get canJoin() {
    return this.phase === "lobby" || (this.phase === "playing" && this.capabilities.lateJoin);
  }

  signal(input: unknown) {
    if (!this.game.validateSignal || this.phase !== "playing") fail("FORBIDDEN");
    try { return this.game.validateSignal(input); }
    catch (error) { throw this.translate(error, "INVALID_REQUEST"); }
  }

  // Queries

  seatOf(accountId: string) {
    const index = this.seats.findIndex((seat) => seat.accountId === accountId && !seat.left);
    return index < 0 ? undefined : index;
  }

  /** Seated players who have not left. */
  activeSeats() { return this.seats.filter((seat) => !seat.left); }

  isParticipant(accountId: string) {
    return this.seatOf(accountId) !== undefined || [...this.spectators.values()].some((spectator) => spectator.accountId === accountId);
  }

  players(): GamePlayer[] {
    return this.seats.map(({ accountId, displayName }, seat) => ({ seat, accountId, displayName }));
  }

  /** The game's projection for one viewer, or null outside play. */
  view(viewer: GameViewer) {
    return this.state === null ? null : this.game.getView(this.state, viewer, this.access());
  }

  deadline() {
    return this.phase === "playing" && this.state !== null ? this.game.nextDeadline?.(this.state) ?? null : null;
  }

  // Lobby

  /** Takes a free seat, or returns the account's existing one bound to this connection. */
  join(accountId: string, displayName: string, connectionId: string, now: number) {
    const existing = this.seatOf(accountId);
    if (existing !== undefined) {
      this.rebind(existing, connectionId, now);
      return existing;
    }
    if (!this.canJoin) throw new ProtocolError("CONFLICT", "This game has already started.");
    if (this.seats.length >= this.game.maxPlayers) throw new ProtocolError("LIMIT", "Every seat is taken.");
    this.dropSpectator(accountId);
    this.seats.push({ accountId, displayName, ready: false, connectionId, awaySince: null, left: false });
    this.bump(now);
    return this.seats.length - 1;
  }

  /** Points a seat at a new connection, such as after a reconnect or from another of the player's devices. */
  rebind(seat: number, connectionId: string, now: number) {
    const current = this.seats[seat]!;
    if (current.connectionId === connectionId && current.awaySince === null) return;
    current.connectionId = connectionId;
    current.awaySince = null;
    this.bump(now);
  }

  spectate(spectator: Spectator, limit: number, now: number) {
    if (!this.game.metadata.spectators) throw new ProtocolError("FORBIDDEN", "This game does not allow spectators.");
    const seat = this.seatOf(spectator.accountId);
    if (seat !== undefined && this.phase !== "lobby") throw new ProtocolError("CONFLICT", "Leave the game before watching it.");
    if (this.spectators.has(spectator.connectionId) && this.spectators.get(spectator.connectionId)!.awaySince === undefined) return;
    if (this.spectators.size >= limit && ![...this.spectators.values()].some(({ accountId }) => accountId === spectator.accountId)) {
      throw new ProtocolError("LIMIT", "This activity has the most spectators allowed.");
    }
    if (seat !== undefined) this.removeSeat(seat, now);
    this.dropSpectator(spectator.accountId);
    this.spectators.set(spectator.connectionId, spectator);
    this.bump(now);
  }

  spectatorAway(connectionId: string, now: number) {
    const spectator = this.spectators.get(connectionId);
    if (!spectator || spectator.awaySince !== undefined) return;
    this.spectators.set(connectionId, { ...spectator, awaySince: now });
    this.bump(now);
  }

  /** Removes a spectator connection; returns whether one was watching. */
  unwatch(connectionId: string, now: number) {
    if (!this.spectators.delete(connectionId)) return false;
    this.bump(now);
    return true;
  }

  private dropSpectator(accountId: string) {
    for (const [connectionId, spectator] of this.spectators) if (spectator.accountId === accountId) this.spectators.delete(connectionId);
  }

  configure(input: unknown, now: number) {
    if (this.phase !== "lobby") throw new ProtocolError("CONFLICT", "Settings can only change in the lobby.");
    this.settings = this.validSettings(input);
    for (const seat of this.seats) seat.ready = false;
    this.bump(now);
  }

  setReady(accountId: string, ready: boolean, now: number) {
    const seat = this.seatOf(accountId);
    if (seat === undefined) fail("FORBIDDEN");
    if (this.phase !== "lobby" || !this.capabilities.readiness) fail("CONFLICT");
    if (this.seats[seat]!.ready === ready) return;
    this.seats[seat]!.ready = ready;
    // Everyone ready with enough players starts the game without another request.
    if (this.startBlocker() === null) this.start(now);
    else this.bump(now);
  }

  /** Why the lobby cannot start yet, or null when it can. */
  startBlocker() {
    if (this.phase !== "lobby") return "notInLobby";
    if (this.seats.length < this.game.minPlayers) return "needPlayers";
    if (this.capabilities.readiness && this.seats.some((seat) => !seat.ready)) return "notReady";
    if (this.seats.some((seat) => seat.awaySince !== null)) return "playerAway";
    return null;
  }

  start(now: number) {
    const blocker = this.startBlocker();
    if (blocker) throw new ProtocolError("CONFLICT", blocker === "notReady" ? "Every player must be ready." :
      blocker === "needPlayers" ? "More players are needed." : blocker === "playerAway" ? "A player is reconnecting." : "The game has already started.");
    const players = this.players();
    const previous = this.previous && this.previous.players.length === players.length &&
      this.previous.players.every(({ accountId }) => players.some((player) => player.accountId === accountId)) ? this.previous : undefined;
    this.transition(now, (context) => {
      this.state = this.game.create(this.settings, players, context, previous);
      this.phase = "playing";
      this.result = null;
      this.startedAt = now;
      context.emit({ type: "started" });
    });
  }

  // Play

  /** Applies a player's action once; a retry with the same `actionId` returns the revision it produced. */
  act(accountId: string, connectionId: string, revision: number, actionId: string, input: unknown, now: number, administer = false) {
    const seat = this.seatOf(accountId);
    if (seat === undefined) throw new ProtocolError("FORBIDDEN", "Only players can make moves.");
    if (this.seats[seat]!.connectionId !== connectionId) throw new ProtocolError("CONFLICT", "This seat is controlled by another of your devices.");
    if (this.phase !== "playing") throw new ProtocolError("CONFLICT", "The game is not running.");
    const key = accountId + "/" + actionId;
    const done = this.actions.get(key);
    if (done !== undefined) return done;
    if (revision > this.stateRevision || (this.capabilities.concurrency === "strict" && revision !== this.stateRevision)) throw new ProtocolError("CONFLICT", "The board changed. Try again.");
    let action: unknown;
    try { action = this.game.validateAction(input); }
    catch (error) { throw this.translate(error, "INVALID_REQUEST"); }
    const access = this.access(administer);
    this.transition(now, (context) => {
      this.state = this.game.onAction(this.state, action, this.players()[seat]!, context, access);
    });
    this.actions.set(key, this.revision);
    while (this.actions.size > (this.capabilities.concurrency === "strict" ? rememberedActions : 2048)) this.actions.delete(this.actions.keys().next().value!);
    return this.revision;
  }

  /** Runs the game's timer, such as a chess flag falling. Returns whether anything changed. */
  tick(now: number) {
    const deadline = this.deadline();
    if (deadline === null || deadline > now || !this.game.onTick) return false;
    const before = this.state;
    this.transition(now, (context) => { this.state = this.game.onTick!(this.state, context); });
    return before !== this.state;
  }

  /**
   * Removes a player for good: a lobby seat is freed; during play the game decides, usually as a forfeit.
   * Returns whether the account was seated.
   */
  leave(accountId: string, now: number) {
    const seat = this.seatOf(accountId);
    if (seat === undefined) {
      const watching = [...this.spectators.values()].filter((spectator) => spectator.accountId === accountId);
      for (const spectator of watching) this.spectators.delete(spectator.connectionId);
      if (watching.length) this.bump(now);
      return false;
    }
    if (this.phase === "playing" && !this.capabilities.competitive) {
      this.removeSeat(seat, now);
    } else if (this.phase === "playing") {
      this.transition(now, (context) => {
        const player = this.players()[seat]!;
        this.seats[seat]!.left = true;
        this.seats[seat]!.connectionId = null;
        if (this.game.onLeave) this.state = this.game.onLeave(this.state, player, context);
        if (!this.game.getResult(this.state) && this.activeSeats().length < this.game.minPlayers) {
          this.finish({ winners: [], draw: false, reason: "abandoned" }, context.emit);
        }
      });
    } else this.removeSeat(seat, now);
    return true;
  }

  /** Marks a player's connection as gone; the seat waits for them until the grace period ends. */
  away(seat: number, now: number) {
    const current = this.seats[seat]!;
    if (current.awaySince !== null) return;
    current.connectionId = null;
    current.awaySince = now;
    if (this.phase === "lobby") current.ready = false;
    this.bump(now);
  }

  /** Back to the lobby with the same players, ready to play again. */
  rematch(now: number) {
    if (!this.capabilities.rematch || this.phase !== "finished") throw new ProtocolError("CONFLICT", "The game has not finished.");
    if (this.state !== null) this.previous = { state: this.state, players: this.players().filter((player) => !this.seats[player.seat]!.left) };
    this.seats = this.seats.filter((seat) => !seat.left).map((seat) => ({ ...seat, ready: false }));
    this.phase = "lobby";
    this.state = null;
    this.result = null;
    this.startedAt = null;
    this.games++;
    this.bump(now);
  }

  // Internals

  private removeSeat(seat: number, now: number) {
    this.seats.splice(seat, 1);
    for (const remaining of this.seats) remaining.ready = false;
    this.bump(now);
  }

  /** Runs one game transition with a fresh context and moves to `finished` when the game reports a result. */
  private transition(now: number, change: (context: ReturnType<typeof createContext>) => void) {
    const context = createContext(now, this.random);
    const before = this.state;
    try { change(context); }
    catch (error) { throw this.translate(error, "CONFLICT"); }
    if (!this.capabilities.competitive && this.state === before && !context.events.length) return;
    if (this.capabilities.competitive && this.phase === "playing" && this.state !== null) {
      const result = this.game.getResult(this.state);
      if (result) this.finish(result, context.emit);
    }
    this.bump(now, context.events);
    this.stateRevision = this.revision;
  }

  private finish(result: GameResult, emit: (event: GameEvent) => void) {
    this.phase = "finished";
    this.result = result;
    emit({ type: "finished", winners: result.winners, draw: result.draw, reason: result.reason });
  }

  private bump(now: number, events: GameEvent[] = []) {
    this.revision++;
    this.events = events;
    this.lastChangeAt = now;
  }

  private validSettings(input: unknown) {
    try { return this.game.validateSettings(input); }
    catch (error) { throw this.translate(error, "INVALID_REQUEST"); }
  }

  /** Rule errors keep their message for players; anything unexpected becomes a plain protocol error. */
  private translate(error: unknown, code: "CONFLICT" | "INVALID_REQUEST") {
    if (error instanceof ProtocolError) return error;
    if (error instanceof GameRuleError) return new ProtocolError("CONFLICT", error.message);
    if (error instanceof GamePayloadError) return new ProtocolError("INVALID_REQUEST", error.message || undefined);
    console.error("Activity game error", error);
    return new ProtocolError(code === "CONFLICT" ? "INTERNAL" : code);
  }
}
