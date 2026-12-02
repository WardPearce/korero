/**
 * Contracts between the activity framework and the games it runs.
 *
 * A game is a set of pure rules: it turns settings into a starting state, applies validated actions, projects the
 * state for each viewer and reports a result. It never touches the network, the database or a clock directly;
 * time, randomness and events come through the {@link GameContext} the framework hands it.
 */

/** How a game advances. Turn-based games only change when someone acts or a deadline passes. */
export type ExecutionMode = "turnBased" | "realTime";

/** A choice offered in the lobby. The framework shows these to clients; the game validates what comes back. */
export type SettingDescriptor =
  | { key: string; kind: "choice"; options: readonly (string | number)[]; default: string | number }
  | { key: string; kind: "boolean"; default: boolean };

export interface ActivityCapabilities {
  lobby: boolean;
  readiness: boolean;
  lateJoin: boolean;
  competitive: boolean;
  rematch: boolean;
  audio: boolean;
  concurrency: "strict" | "ordered" | "merge";
}

export const gameCapabilities: ActivityCapabilities = {
  lobby: true, readiness: true, lateJoin: false, competitive: true, rematch: true, audio: true, concurrency: "strict",
};

export const socialCapabilities: ActivityCapabilities = {
  lobby: false, readiness: false, lateJoin: true, competitive: false, rematch: false, audio: false, concurrency: "ordered",
};

export interface ActivityAccess {
  organiserId: string;
  controllerId: string;
  administer: boolean;
}

export interface GameMetadata {
  /** English fallback; clients translate by game ID. */
  name: string;
  description: string;
  category: "board" | "card" | "party" | "arcade" | "social" | "creative";
  mode: ExecutionMode;
  spectators: boolean;
  settings: readonly SettingDescriptor[];
}

/** A seated player as games see them. Seats are numbered from zero in lobby order. */
export interface GamePlayer {
  seat: number;
  accountId: string;
  displayName: string;
}

/** Who a view is projected for. Spectators never see a seat's private information. */
export type GameViewer = { kind: "player"; seat: number } | { kind: "spectator" };

/** Something that happened in a transition, for clients to animate and play sounds for. Never replayed from snapshots. */
export interface GameEvent {
  type: string;
  [key: string]: unknown;
}

export interface GameResult {
  /** Seats that won. Empty for a draw or an abandoned game. */
  winners: number[];
  draw: boolean;
  /** Why the game ended, e.g. `checkmate`, `resignation`, `timeout`. Clients translate it. */
  reason: string;
  /** Per-seat match points, when the game keeps score. */
  scores?: number[];
}

/** The services a game may use. Everything time- or chance-dependent goes through here so rules stay testable. */
export interface GameContext {
  /** Milliseconds since the epoch, fixed for the duration of one transition. */
  readonly now: number;
  /** A uniformly distributed integer in `[min, max]`, from a cryptographically secure source without modulo bias. */
  randomInt(min: number, max: number): number;
  /** Records an event for clients; events travel with the state revision they produced. */
  emit(event: GameEvent): void;
}

/** The game that just finished at the same table, when the same accounts play again. */
export interface PreviousGame<State> {
  state: State;
  players: readonly GamePlayer[];
}

/** Thrown by rules for a well-formed action that is not allowed right now. Clients show the message. */
export class GameRuleError extends Error {}

/** Thrown when a payload does not have the shape a game expects. */
export class GamePayloadError extends Error {}

/**
 * One game's rules. `State` is private to the server, `View` is what one viewer may see,
 * `Action` is a validated player request and `Settings` are the lobby choices.
 */
export interface GameDefinition<State = unknown, Action = unknown, View = unknown, Settings = unknown> {
  readonly id: string;
  /** Bumped when state or view shapes change incompatibly. Clients check it before rendering. */
  readonly version: number;
  readonly metadata: GameMetadata;
  readonly capabilities?: ActivityCapabilities;
  /** Extra projection data fetched in bounded pages. Only current participants can read it. */
  readData?(state: State, revision: number | undefined, offset: number): unknown;
  /** Validates a transient message without changing the document or activity revision. */
  validateSignal?(input: unknown): unknown;
  readonly minPlayers: number;
  readonly maxPlayers: number;

  /** Returns complete settings from untrusted input, filling defaults. Throws {@link GamePayloadError}. */
  validateSettings(input: unknown): Settings;
  /** Returns a typed action from untrusted input. Throws {@link GamePayloadError}. */
  validateAction(input: unknown): Action;

  /** `previous` is the last game at this table when the same accounts play again, so games can swap colours or starters. */
  create(settings: Settings, players: readonly GamePlayer[], context: GameContext, previous?: PreviousGame<State>): State;
  /** Applies an action. Throws {@link GameRuleError} when it is not allowed. Must not mutate `state`. */
  onAction(state: State, action: Action, player: GamePlayer, context: GameContext, access?: ActivityAccess): State;
  getView(state: State, viewer: GameViewer, access?: ActivityAccess): View;
  getResult(state: State): GameResult | null;

  /** A seated player left for good during play. Two-player games usually forfeit them. */
  onLeave?(state: State, player: GamePlayer, context: GameContext): State;
  /** The next time `onTick` must run, such as a chess clock flag. Null when nothing is scheduled. */
  nextDeadline?(state: State): number | null;
  onTick?(state: State, context: GameContext): State;
}

/** A definition with its type parameters erased, as the registry and sessions hold it. */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
export type AnyGameDefinition = GameDefinition<any, any, any, any>;
