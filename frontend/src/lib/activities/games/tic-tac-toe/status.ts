/** The view the tic-tac-toe server sends. Seat 0 plays X and seat 1 plays O. */
export interface TicTacToeView {
  bestOf: number;
  board: (0 | 1 | null)[];
  turn: 0 | 1;
  starter: 0 | 1;
  round: number;
  scores: [number, number];
  draws: number;
  lastCell: number | null;
  roundOver: { winner: 0 | 1 | null; line: number[] | null } | null;
  nextRoundAt: number | null;
  forfeited: 0 | 1 | null;
  matchOver: boolean;
}

export type TicTacToeAction = { type: "place"; cell: number };

export function ticTacToeTurn(view: unknown) {
  const state = view as TicTacToeView;
  return state.matchOver || state.roundOver ? null : state.turn;
}
