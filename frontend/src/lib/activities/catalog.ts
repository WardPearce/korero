import type { Component } from "svelte";
import type * as Phaser from "phaser";
import { Crown, Dices, Hash } from "@lucide/svelte";
import type { ActivityDetail } from "korero-chat/source";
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

export interface GameClient {
  id: string;
  /** Matches the server's game version this client can draw. */
  version: number;
  icon: Component;
  /** Whose turn it is in a view, or null when nobody needs to act. Light enough for the header and channel tree. */
  turn(view: unknown): number | null;
  load(): Promise<GameModule>;
  controls?(): Promise<{ default: GameControls }>;
}

/**
 * Every game the client can draw. The server decides which of these it offers; a game the client does not know
 * is listed but cannot be opened. Adding a game means adding one entry here.
 */
export const gameClients: readonly GameClient[] = [
  { id: "chess", version: 1, icon: Crown, turn: chessTurn, load: () => import("./games/chess/module"),
    controls: () => import("./games/chess/ChessControls.svelte") },
  { id: "tic-tac-toe", version: 1, icon: Hash, turn: ticTacToeTurn, load: () => import("./games/tic-tac-toe/module"),
    controls: () => import("./games/tic-tac-toe/TicTacToeControls.svelte") },
  { id: "backgammon", version: 1, icon: Dices, turn: backgammonTurn, load: () => import("./games/backgammon/module"),
    controls: () => import("./games/backgammon/BackgammonControls.svelte") },
];

export function gameClient(id: string) {
  return gameClients.find((client) => client.id === id);
}

/** Whose turn it is in an activity, when it is running. */
export function activityTurn(detail: ActivityDetail | null | undefined) {
  if (!detail || detail.phase !== "playing" || !detail.view) return null;
  return gameClient(detail.gameId)?.turn(detail.view) ?? null;
}
