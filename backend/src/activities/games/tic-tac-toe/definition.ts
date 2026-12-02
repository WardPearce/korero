import { GamePayloadError, GameRuleError, type GameDefinition } from "../../types";
import { isFull, roundsToWin, winningLine, type Cell, type Mark } from "./rules";

export interface TicTacToeSettings { bestOf: 1 | 3 | 5 }

export type TicTacToeAction = { type: "place"; cell: number };

export interface TicTacToeState {
  bestOf: number;
  board: Cell[];
  turn: Mark;
  /** Who started the current round; the other seat starts the next one. */
  starter: Mark;
  /** Who started the first round, so a rematch can begin with the other player. */
  firstStarter: Mark;
  round: number;
  scores: [number, number];
  draws: number;
  lastCell: number | null;
  /** How the finished round ended, shown until the next round begins. */
  roundOver: { winner: Mark | null; line: number[] | null } | null;
  nextRoundAt: number | null;
  /** The seat that left mid-match. */
  forfeited: Mark | null;
  matchOver: boolean;
}

/** Everything in tic-tac-toe is public, so every viewer sees the same thing. */
export type TicTacToeView = Omit<TicTacToeState, "firstStarter">;

/** How long a finished round stays on screen before the next one starts. */
export const roundPauseMs = 2500;

const bestOfOptions = [1, 3, 5] as const;

function nextRound(state: TicTacToeState): TicTacToeState {
  const starter = (1 - state.starter) as Mark;
  return { ...state, board: Array(9).fill(null), turn: starter, starter, round: state.round + 1, lastCell: null, roundOver: null, nextRoundAt: null };
}

/** The match is over once a player has won enough rounds, or every round has been played. */
function matchDecided(state: TicTacToeState) {
  const needed = roundsToWin(state.bestOf);
  return state.scores.some((score) => score >= needed) || state.round >= state.bestOf;
}

export const ticTacToe: GameDefinition<TicTacToeState, TicTacToeAction, TicTacToeView, TicTacToeSettings> = {
  id: "tic-tac-toe",
  version: 1,
  minPlayers: 2,
  maxPlayers: 2,
  metadata: {
    name: "Tic-tac-toe",
    description: "Take turns placing X and O. Three in a row wins the round.",
    category: "board",
    mode: "turnBased",
    spectators: true,
    settings: [{ key: "bestOf", kind: "choice", options: bestOfOptions, default: 1 }],
  },

  validateSettings(input) {
    const bestOf = (input as { bestOf?: unknown } | undefined)?.bestOf ?? 1;
    if (!bestOfOptions.includes(bestOf as 1)) throw new GamePayloadError("Choose best of 1, 3 or 5.");
    return { bestOf: bestOf as TicTacToeSettings["bestOf"] };
  },

  validateAction(input) {
    const { type, cell } = (input ?? {}) as { type?: unknown; cell?: unknown };
    if (type !== "place" || !Number.isInteger(cell) || (cell as number) < 0 || (cell as number) > 8) throw new GamePayloadError();
    return { type, cell: cell as number };
  },

  create({ bestOf }, _players, context, previous) {
    const starter: Mark = previous ? (1 - previous.state.firstStarter) as Mark : 0;
    context.emit({ type: "round", round: 1, starter });
    return { bestOf, board: Array(9).fill(null), turn: starter, starter, firstStarter: starter, round: 1, scores: [0, 0], draws: 0,
      lastCell: null, roundOver: null, nextRoundAt: null, forfeited: null, matchOver: false };
  },

  onAction(state, action, player, context) {
    if (state.matchOver) throw new GameRuleError("The match is over.");
    if (state.roundOver) throw new GameRuleError("Wait for the next round.");
    if (player.seat !== state.turn) throw new GameRuleError("It is not your turn.");
    if (state.board[action.cell] !== null) throw new GameRuleError("That square is taken.");
    const board = [...state.board];
    board[action.cell] = state.turn;
    context.emit({ type: "place", cell: action.cell, mark: state.turn });
    const win = winningLine(board);
    if (!win && !isFull(board)) return { ...state, board, lastCell: action.cell, turn: (1 - state.turn) as Mark };

    const scores: [number, number] = [...state.scores];
    if (win) scores[win.mark]++;
    const finished: TicTacToeState = { ...state, board, lastCell: action.cell, scores, draws: state.draws + (win ? 0 : 1),
      roundOver: { winner: win?.mark ?? null, line: win?.line ?? null } };
    context.emit({ type: "roundOver", winner: win?.mark ?? null, line: win?.line ?? null });
    if (matchDecided(finished)) return { ...finished, matchOver: true };
    return { ...finished, nextRoundAt: context.now + roundPauseMs };
  },

  onLeave(state, player) {
    return state.matchOver ? state : { ...state, forfeited: player.seat as Mark, matchOver: true, nextRoundAt: null };
  },

  nextDeadline: (state) => state.nextRoundAt,

  onTick(state, context) {
    if (state.nextRoundAt === null || context.now < state.nextRoundAt) return state;
    const next = nextRound(state);
    context.emit({ type: "round", round: next.round, starter: next.starter });
    return next;
  },

  getView({ firstStarter: _, ...view }) {
    return view;
  },

  getResult(state) {
    if (!state.matchOver) return null;
    const scores = [...state.scores];
    if (state.forfeited !== null) return { winners: [1 - state.forfeited], draw: false, reason: "forfeit", scores };
    if (scores[0] === scores[1]) return { winners: [], draw: true, reason: "draw", scores };
    return { winners: [scores[0]! > scores[1]! ? 0 : 1], draw: false, reason: state.bestOf > 1 ? "match" : "line", scores };
  },
};
