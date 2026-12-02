import { describe, expect, test } from "bun:test";
import { Chess } from "chess.js";
import { createContext } from "../../../src/activities/context";
import { chess, type ChessAction, type ChessState } from "../../../src/activities/games/chess/definition";
import { canMate, positionKey } from "../../../src/activities/games/chess/rules";
import type { GamePlayer } from "../../../src/activities/types";

const players: GamePlayer[] = [{ seat: 0, accountId: "a", displayName: "A" }, { seat: 1, accountId: "b", displayName: "B" }];
const fixed = (value: number) => () => value;

function start(minutes: 0 | 1 | 3 = 0, increment: 0 | 1 | 2 = 0, now = 0) {
  return chess.create({ minutes, increment, colours: "firstSeat" }, players, createContext(now, fixed(0)));
}

function from(fen: string, overrides: Partial<ChessState> = {}): ChessState {
  return { ...start(), fen, positions: { [positionKey(fen)]: 1 }, ...overrides };
}

/** Plays SAN moves alternately, White as seat 0. */
function moves(state: ChessState, sans: string[], now = 0) {
  for (const san of sans) {
    const board = new Chess(state.fen);
    const move = board.move(san);
    const seat = board.turn() === "b" ? 0 : 1;
    state = chess.onAction(state, { type: "move", from: move.from, to: move.to, ...(move.promotion ? { promotion: move.promotion as "q" } : {}) },
      players[seat]!, createContext(now));
  }
  return state;
}

const act = (state: ChessState, seat: number, action: ChessAction, now = 0) => {
  const context = createContext(now);
  return { state: chess.onAction(state, action, players[seat]!, context), events: context.events };
};

describe("chess", () => {
  test("seat colours follow the setting and swap for a rematch", () => {
    expect(start().whiteSeat).toBe(0);
    const swapped = chess.create({ minutes: 0, increment: 0, colours: "firstSeat" }, players, createContext(0), { state: start(), players });
    expect(swapped.whiteSeat).toBe(1);
    const random = chess.create({ minutes: 0, increment: 0, colours: "random" }, players, createContext(0, fixed(1)));
    expect(random.whiteSeat).toBe(1);
  });

  test("illegal moves and moving out of turn are rejected", () => {
    const state = start();
    expect(() => act(state, 0, { type: "move", from: "e2", to: "e5" })).toThrow("not legal");
    expect(() => act(state, 1, { type: "move", from: "e7", to: "e5" })).toThrow("not your turn");
    expect(() => chess.validateAction({ type: "move", from: "z9", to: "e4" })).toThrow();
  });

  test("castling, en passant and promotion are played and reported", () => {
    const castled = moves(start(), ["e4", "e5", "Nf3", "Nc6", "Bc4", "Bc5"]);
    const { events } = act(castled, 0, { type: "move", from: "e1", to: "g1" });
    expect(events[0]).toMatchObject({ type: "move", san: "O-O", castle: true });

    const passant = moves(start(), ["e4", "a6", "e5", "d5"]);
    const capture = act(passant, 0, { type: "move", from: "e5", to: "d6" });
    expect(capture.events[0]).toMatchObject({ enPassant: true, capture: true });

    const promoting = from("8/P6k/8/8/8/8/8/K7 w - - 0 1");
    expect(() => act(promoting, 0, { type: "move", from: "a7", to: "a8" })).toThrow("promote");
    const promoted = act(promoting, 0, { type: "move", from: "a7", to: "a8", promotion: "n" });
    expect(promoted.events[0]).toMatchObject({ promotion: "n" });
    expect(promoted.state.fen.startsWith("N7")).toBe(true);
  });

  test("checkmate and stalemate end the game", () => {
    const mated = moves(start(), ["f3", "e5", "g4", "Qh4#"]);
    expect(chess.getResult(mated)).toEqual({ winners: [1], draw: false, reason: "checkmate" });
    const stalemate = act(from("7k/8/6Q1/8/8/8/8/K7 w - - 0 1"), 0, { type: "move", from: "g6", to: "f7" }).state;
    expect(chess.getResult(stalemate)).toMatchObject({ draw: true, reason: "stalemate" });
  });

  test("threefold repetition and the fifty-move rule are claims", () => {
    const shuffle = ["Nf3", "Nf6", "Ng1", "Ng8", "Nf3", "Nf6", "Ng1", "Ng8"];
    const repeated = moves(start(), shuffle);
    expect(chess.getResult(repeated)).toBeNull();
    expect(chess.getView(repeated, { kind: "spectator" }).claimable.threefold).toBe(true);
    expect(chess.getResult(act(repeated, 1, { type: "claimDraw" }).state)).toMatchObject({ reason: "threefoldRepetition" });
    expect(() => act(start(), 0, { type: "claimDraw" })).toThrow("cannot be claimed");

    const fifty = from("4k3/8/8/8/8/8/8/4K2R w - - 100 80");
    expect(chess.getResult(act(fifty, 0, { type: "claimDraw" }).state)).toMatchObject({ reason: "fiftyMoveRule" });
  });

  test("fivefold repetition and the seventy-five-move rule end the game automatically", () => {
    const shuffle = ["Nf3", "Nf6", "Ng1", "Ng8"];
    const fivefold = moves(start(), [...shuffle, ...shuffle, ...shuffle, ...shuffle]);
    expect(chess.getResult(fivefold)).toMatchObject({ reason: "fivefoldRepetition" });

    const seventyFive = act(from("4k3/8/8/8/8/8/8/R3K3 w - - 149 120"), 0, { type: "move", from: "a1", to: "a2" }).state;
    expect(chess.getResult(seventyFive)).toMatchObject({ reason: "seventyFiveMoveRule" });
  });

  test("insufficient material is a draw", () => {
    const state = act(from("4k3/8/8/8/8/8/3q4/4K3 w - - 0 1"), 0, { type: "move", from: "e1", to: "d2" }).state;
    expect(chess.getResult(state)).toMatchObject({ draw: true, reason: "insufficientMaterial" });
  });

  test("draw offers can be accepted or declined; resigning loses", () => {
    const offered = act(start(), 0, { type: "offerDraw" });
    expect(offered.events[0]).toMatchObject({ type: "drawOffered", color: "w" });
    expect(() => act(offered.state, 0, { type: "acceptDraw" })).toThrow();
    expect(chess.getResult(act(offered.state, 1, { type: "acceptDraw" }).state)).toMatchObject({ reason: "agreement", draw: true });
    expect(act(offered.state, 1, { type: "declineDraw" }).state.drawOffer).toBeNull();
    expect(chess.getResult(act(start(), 1, { type: "resign" }).state)).toEqual({ winners: [0], draw: false, reason: "resignation" });
  });

  test("clocks run on the server, add increments and flag on the deadline", () => {
    let state = start(1, 2, 1000);
    expect(chess.nextDeadline!(state)).toBe(61_000);
    state = act(state, 0, { type: "move", from: "e2", to: "e4" }, 11_000).state;
    expect(state.remaining).toEqual([52_000, 60_000]);
    expect(chess.nextDeadline!(state)).toBe(71_000);
    const flagged = chess.onTick!(state, createContext(71_000));
    expect(chess.getResult(flagged)).toEqual({ winners: [0], draw: false, reason: "timeout" });
    // A move arriving after the flag fell does not count.
    const late = act(state, 1, { type: "move", from: "e7", to: "e5" }, 80_000).state;
    expect(chess.getResult(late)).toMatchObject({ reason: "timeout" });
  });

  test("a flag fall is a draw when the opponent cannot possibly mate", () => {
    const lone = from("4k3/8/8/8/8/8/4P3/4K3 b - - 0 1", { clock: { initialMs: 1000, incrementMs: 0 }, remaining: [1000, 1000], turnStartedAt: 0 });
    // White still has a pawn, so Black flagging loses.
    expect(chess.getResult(chess.onTick!(lone, createContext(2000)))).toMatchObject({ winners: [0], reason: "timeout" });
    const bare = from("4k3/4p3/8/8/8/8/8/4K3 w - - 0 1", { clock: { initialMs: 1000, incrementMs: 0 }, remaining: [1000, 1000], turnStartedAt: 0 });
    // White flags, but Black's lone pawn could still promote and mate, so Black wins.
    expect(chess.getResult(chess.onTick!(bare, createContext(2000)))).toMatchObject({ winners: [1] });
    const knight = from("4k3/8/8/8/8/8/8/4KN2 b - - 0 1", { clock: { initialMs: 1000, incrementMs: 0 }, remaining: [1000, 1000], turnStartedAt: 0 });
    expect(chess.getResult(chess.onTick!(knight, createContext(2000)))).toMatchObject({ draw: true, reason: "timeoutVsInsufficientMaterial" });
  });

  test("mating material follows the timeout rule", () => {
    expect(canMate(new Chess("4k3/8/8/8/8/8/8/4K3 w - - 0 1"), "w")).toBe(false);
    expect(canMate(new Chess("4k3/8/8/8/8/8/8/3NK3 w - - 0 1"), "w")).toBe(false);
    expect(canMate(new Chess("4k3/4p3/8/8/8/8/8/3NK3 w - - 0 1"), "w")).toBe(true);
    expect(canMate(new Chess("4k3/8/8/8/8/8/8/2B1KB2 w - - 0 1"), "w")).toBe(true);
    expect(canMate(new Chess("4k3/8/8/8/8/8/8/2NNK3 w - - 0 1"), "w")).toBe(true);
  });

  test("legal moves are only shown to the player to move", () => {
    const state = start();
    expect(chess.getView(state, { kind: "player", seat: 0 }).legalMoves).toHaveLength(20);
    expect(chess.getView(state, { kind: "player", seat: 1 }).legalMoves).toHaveLength(0);
    expect(chess.getView(state, { kind: "spectator" }).legalMoves).toHaveLength(0);
  });

  test("leaving during play forfeits", () => {
    expect(chess.getResult(chess.onLeave!(start(), players[0]!, createContext(0)))).toMatchObject({ winners: [1], reason: "abandoned" });
  });
});
