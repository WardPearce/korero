/**
 * Types and state helpers for game activities: multiplayer games played inside a voice channel. The server runs
 * every game; clients send actions and render the state it sends back.
 */

/** A lobby option a game offers, such as a time control or match length. */
export type ActivitySetting =
  | { key: string; kind: "choice"; options: (string | number)[]; default: string | number }
  | { key: string; kind: "boolean"; default: boolean };

/** A game the server offers. `name` and `description` are English fallbacks; clients translate by `id`. */
export interface ActivityGame {
  id: string;
  version: number;
  minPlayers: number;
  maxPlayers: number;
  name: string;
  description: string;
  category: "board" | "card" | "party" | "arcade";
  mode: "turnBased" | "realTime";
  spectators: boolean;
  settings: ActivitySetting[];
}

export type ActivityPhase = "lobby" | "playing" | "finished";

/** What everyone who can see a voice channel learns about its activity. Never includes game state. */
export interface ActivitySummary {
  id: string;
  channelId: string;
  gameId: string;
  phase: ActivityPhase;
  organiserId: string;
  players: { accountId: string; displayName: string; away: boolean }[];
  maxPlayers: number;
  spectatorCount: number;
  createdAt: number;
}

export interface ActivityResult {
  /** Winning seats; empty for a draw or an abandoned game. */
  winners: number[];
  draw: boolean;
  /** Why it ended, such as `checkmate` or `resignation`. */
  reason: string;
  scores?: number[];
}

export interface ActivityGameEvent { type: string; [key: string]: unknown }

/** One activity as this connection sees it: the lobby, and the game projected for its seat or as a spectator. */
export interface ActivityDetail<View = unknown> {
  id: string;
  channelId: string;
  gameId: string;
  gameVersion: number;
  phase: ActivityPhase;
  /** Increases with every change, so later snapshots replace earlier ones. */
  revision: number;
  /** The revision at which the game state last changed. Send it with actions. */
  stateRevision: number;
  organiserId: string;
  settings: Record<string, unknown>;
  players: { seat: number; accountId: string; displayName: string; ready: boolean; away: boolean; awayUntil: number | null; left: boolean }[];
  spectators: { accountId: string; displayName: string }[];
  spectatorCount: number;
  you: { seat: number | null; spectator: boolean; controlling: boolean };
  view: View | null;
  result: ActivityResult | null;
  /** What happened in the change to `revision`. Play sounds and animations only when this is the next revision you expected. */
  events: ActivityGameEvent[];
  /** The server clock when this was sent, for showing clocks without trusting the device's time. */
  serverTime: number;
  createdAt: number;
  startedAt: number | null;
  /** Games finished at this table before the current one. */
  games: number;
  /** Why the lobby cannot start yet: `needPlayers`, `notReady`, `playerAway` or `notInLobby`. */
  startBlocker: string | null;
  permissions: { configure: boolean; start: boolean; rematch: boolean; join: boolean; spectate: boolean; end: boolean };
}

export type ActivityCloseReason = "ended" | "empty" | "inactive" | "channelRemoved" | "disabled" | "shutdown" | "error";

/** Requests a client may send about activities. */
export type ActivityOperation = "activity.list" | "activity.create" | "activity.join" | "activity.spectate" | "activity.leave" |
  "activity.configure" | "activity.ready" | "activity.start" | "activity.action" | "activity.state.get" | "activity.rematch" | "activity.end";

export const activityOperations: readonly ActivityOperation[] = ["activity.list", "activity.create", "activity.join", "activity.spectate",
  "activity.leave", "activity.configure", "activity.ready", "activity.start", "activity.action", "activity.state.get", "activity.rematch",
  "activity.end"];

export function isActivityDetail(value: unknown): value is ActivityDetail {
  const detail = value as Partial<ActivityDetail> | null;
  return typeof detail?.id === "string" && typeof detail.revision === "number" && typeof detail.phase === "string" && typeof detail.you === "object";
}

/** Keeps the newest snapshot of an activity: a different activity replaces it, the same one only moves forward. */
export function newerActivity(current: ActivityDetail | null | undefined, next: ActivityDetail) {
  return !current || current.id !== next.id || next.revision > current.revision ? next : current;
}

/** Applies a summary event to the snapshot's activity list. */
export function applyActivitySummary(activities: readonly ActivitySummary[] | undefined, type: string, payload: unknown) {
  const list = activities ?? [];
  if (type === "activity.closed") {
    const { activityId } = payload as { activityId: string };
    return list.filter(({ id }) => id !== activityId);
  }
  const summary = payload as ActivitySummary;
  return [...list.filter(({ id }) => id !== summary.id), summary];
}

/** An ID for one action, so the server can tell a retry from a new move. */
export function activityActionId() {
  const bytes = crypto.getRandomValues(new Uint8Array(12));
  return Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
}
