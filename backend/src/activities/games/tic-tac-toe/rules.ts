/**
 * Tic-tac-toe rules, kept free of the activity framework so they are easy to read and test.
 * Seat 0 plays X and seat 1 plays O. The starting seat alternates every round.
 */

export type Mark = 0 | 1;
export type Cell = Mark | null;

export const lines = [
  [0, 1, 2], [3, 4, 5], [6, 7, 8],
  [0, 3, 6], [1, 4, 7], [2, 5, 8],
  [0, 4, 8], [2, 4, 6],
] as const;

/** The completed line and who owns it, or null. */
export function winningLine(board: readonly Cell[]) {
  for (const line of lines) {
    const [a, b, c] = line;
    const mark = board[a];
    if (mark !== null && mark !== undefined && mark === board[b] && mark === board[c]) return { mark, line: [...line] };
  }
  return null;
}

export const isFull = (board: readonly Cell[]) => board.every((cell) => cell !== null);

/** Rounds a player must win to take a best-of-`bestOf` match. */
export const roundsToWin = (bestOf: number) => Math.floor(bestOf / 2) + 1;
