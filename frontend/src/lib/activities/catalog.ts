import type { Component } from "svelte";
import type * as Phaser from "phaser";
import { Crown, Dices, Hash, MonitorPlay, PencilRuler } from "@lucide/svelte";
import type { ActivityDetail, ActivityGameEvent, ActivitySignal } from "korero-chat/source";
import type { SoundBank } from "./audio/types";
import { backgammonTurn } from "./games/backgammon/status";
import { chessTurn } from "./games/chess/status";
import { ticTacToeTurn } from "./games/tic-tac-toe/status";

/** A game's heavy client code: its Phaser scene and sounds, loaded only when an activity of that game opens. */
export interface GameModule {
  Scene: new () => Phaser.Scene;
  sounds: SoundBank;
}

/** Svelte controls shown beside the board: move lists, game buttons and accessible alternatives to the canvas. */
export type GameControls = Component<{ detail: ActivityDetail; act: (action: unknown) => Promise<boolean>; busy: boolean }>;

export interface ActivityRendererProps {
  detail: ActivityDetail;
  accountId: string;
  signals: readonly ActivitySignal[];
  act(action: unknown): Promise<{ revision: number; events?: ActivityGameEvent[] }>;
  read<T>(offset?: number, revision?: number): Promise<T>;
  signal(data: unknown): Promise<unknown>;
  sampleClock(): Promise<number>;
}

interface ClientMetadata {
  id: string;
  /** Matches the server's game version this client can draw. */
  version: number;
  icon: Component;
  /** Whose turn it is in a view, or null when nobody needs to act. Light enough for the header and channel tree. */
  turn?(view: unknown): number | null;
}

type GameClient = ClientMetadata & ({
  renderer: "phaser";
  load(): Promise<GameModule>;
  controls?(): Promise<{ default: GameControls }>;
} | {
  renderer: "svelte";
  load(): Promise<{ default: Component<ActivityRendererProps> }>;
});

/**
 * Every game the client can draw. The server decides which of these it offers; a game the client does not know
 * is listed but cannot be opened. Adding a game means adding one entry here.
 */
export const gameClients: readonly GameClient[] = [
  { renderer: "phaser", id: "chess", version: 1, icon: Crown, turn: chessTurn, load: () => import("./games/chess/module"),
    controls: () => import("./games/chess/ChessControls.svelte") },
  { renderer: "phaser", id: "tic-tac-toe", version: 1, icon: Hash, turn: ticTacToeTurn, load: () => import("./games/tic-tac-toe/module"),
    controls: () => import("./games/tic-tac-toe/TicTacToeControls.svelte") },
  { renderer: "phaser", id: "backgammon", version: 1, icon: Dices, turn: backgammonTurn, load: () => import("./games/backgammon/module"),
    controls: () => import("./games/backgammon/BackgammonControls.svelte") },
  { renderer: "svelte", id: "watch-party", version: 1, icon: MonitorPlay, load: () => import("./watch/WatchParty.svelte") },
  { renderer: "svelte", id: "whiteboard", version: 1, icon: PencilRuler, load: () => import("./drawing/Whiteboard.svelte") },
];

export function gameClient(id: string) {
  return gameClients.find((client) => client.id === id);
}

/** Whose turn it is in an activity, when it is running. */
export function activityTurn(detail: ActivityDetail | null | undefined) {
  if (!detail || detail.phase !== "playing" || !detail.view) return null;
  return gameClient(detail.gameId)?.turn?.(detail.view) ?? null;
}
