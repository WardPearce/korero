export type From = number | "bar";
export type To = number | "off";
export interface Step { from: From; to: To; die: number; hit: boolean }

/** The view the backgammon server sends. Side 0 moves from point 24 to 1 (indices 23 to 0); positive counts are side 0. */
export interface BackgammonView {
  points: number[];
  bar: [number, number];
  off: [number, number];
  matchLength: number;
  cubeEnabled: boolean;
  turn: 0 | 1;
  phase: "roll" | "move" | "doubleOffered" | "gameOver" | "matchOver";
  dice: [number, number] | null;
  remaining: number[];
  moved: Step[];
  cube: { value: number; owner: 0 | 1 | null };
  crawford: boolean;
  crawfordPlayed: boolean;
  scores: [number, number];
  game: number;
  openingRoll: [number, number] | null;
  lastGame: { winner: 0 | 1; points: number; kind: "single" | "gammon" | "backgammon" | "refused" } | null;
  nextGameAt: number | null;
  matchWinner: 0 | 1 | null;
  reason: string | null;
  legalSteps: Step[];
  canDouble: boolean;
  canEndTurn: boolean;
  canUndo: boolean;
  pips: [number, number];
}

export type BackgammonAction =
  | { type: "roll" | "double" | "accept" | "refuse" | "undo" | "endTurn" | "resign" }
  | { type: "move"; from: From; to: To; die: number };

/** Who must act: the player on turn, or their opponent while a double waits for an answer. */
export function backgammonTurn(view: unknown) {
  const state = view as BackgammonView;
  if (state.phase === "doubleOffered") return 1 - state.turn;
  return state.phase === "roll" || state.phase === "move" ? state.turn : null;
}

/** A point's number as its owner counts it, 1-24. */
export const pointNumber = (side: 0 | 1, index: number) => side === 0 ? index + 1 : 24 - index;
