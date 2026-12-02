import { describe, expect, test } from "bun:test";
import { createContext } from "../../../src/activities/context";
import { roundPauseMs, ticTacToe, type TicTacToeState } from "../../../src/activities/games/tic-tac-toe/definition";
import { winningLine } from "../../../src/activities/games/tic-tac-toe/rules";
import type { GamePlayer } from "../../../src/activities/types";

const players: GamePlayer[] = [{ seat: 0, accountId: "a", displayName: "A" }, { seat: 1, accountId: "b", displayName: "B" }];

function place(state: TicTacToeState, cells: number[], now = 0) {
  for (const cell of cells) state = ticTacToe.onAction(state, { type: "place", cell }, players[state.turn]!, createContext(now));
  return state;
}

describe("tic-tac-toe", () => {
  test("detects every line and no false wins", () => {
    expect(winningLine([0, 0, 0, null, 1, 1, null, null, null])).toEqual({ mark: 0, line: [0, 1, 2] });
    expect(winningLine([1, 0, 0, null, 1, 0, null, null, 1])).toEqual({ mark: 1, line: [0, 4, 8] });
    expect(winningLine([0, 1, 0, 0, 1, 1, 1, 0, 0])).toBeNull();
  });

  test("players alternate and cannot play out of turn or on taken squares", () => {
    const state = ticTacToe.create({ bestOf: 1 }, players, createContext(0));
    expect(() => ticTacToe.onAction(state, { type: "place", cell: 0 }, players[1]!, createContext(0))).toThrow("not your turn");
    const next = place(state, [4]);
    expect(() => ticTacToe.onAction(next, { type: "place", cell: 4 }, players[1]!, createContext(0))).toThrow("taken");
    expect(() => ticTacToe.validateAction({ type: "place", cell: 9 })).toThrow();
  });

  test("a single round ends the match with the winning line", () => {
    const won = place(ticTacToe.create({ bestOf: 1 }, players, createContext(0)), [0, 3, 1, 4, 2]);
    expect(won.roundOver).toEqual({ winner: 0, line: [0, 1, 2] });
    expect(ticTacToe.getResult(won)).toEqual({ winners: [0], draw: false, reason: "line", scores: [1, 0] });
  });

  test("a full board without a line is a draw", () => {
    const drawn = place(ticTacToe.create({ bestOf: 1 }, players, createContext(0)), [0, 1, 2, 4, 3, 5, 7, 6, 8]);
    expect(ticTacToe.getResult(drawn)).toMatchObject({ draw: true, winners: [] });
  });

  test("best of three alternates the starter and tracks the score", () => {
    let state = place(ticTacToe.create({ bestOf: 3 }, players, createContext(0)), [0, 3, 1, 4, 2], 100);
    expect(ticTacToe.getResult(state)).toBeNull();
    expect(ticTacToe.nextDeadline!(state)).toBe(100 + roundPauseMs);
    expect(() => place(state, [8])).toThrow("next round");
    state = ticTacToe.onTick!(state, createContext(100 + roundPauseMs));
    expect(state).toMatchObject({ round: 2, starter: 1, turn: 1, scores: [1, 0] });
    state = place(state, [0, 3, 1, 4, 2]);
    expect(state.scores).toEqual([1, 1]);
    state = ticTacToe.onTick!(state, createContext(Number.MAX_SAFE_INTEGER));
    state = place(state, [6, 0, 7, 1, 8]);
    expect(ticTacToe.getResult(state)).toEqual({ winners: [0], draw: false, reason: "match", scores: [2, 1] });
  });

  test("a rematch starts with the other player and leaving forfeits", () => {
    const first = ticTacToe.create({ bestOf: 1 }, players, createContext(0));
    expect(ticTacToe.create({ bestOf: 1 }, players, createContext(0), { state: first, players }).turn).toBe(1);
    expect(ticTacToe.getResult(ticTacToe.onLeave!(first, players[1]!, createContext(0)))).toMatchObject({ winners: [0], reason: "forfeit" });
  });
});
