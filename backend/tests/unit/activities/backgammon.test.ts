import { describe, expect, test } from "bun:test";
import { createContext } from "../../../src/activities/context";
import { backgammon, type BackgammonState } from "../../../src/activities/games/backgammon/definition";
import { applyStep, gameMultiplier, legalSteps, pipCount, singleSteps, startingPosition, type Position, type Side } from "../../../src/activities/games/backgammon/rules";
import type { GamePlayer } from "../../../src/activities/types";

const players: GamePlayer[] = [{ seat: 0, accountId: "a", displayName: "A" }, { seat: 1, accountId: "b", displayName: "B" }];

/** A position from point counts: `white` and `black` map each side's own point number (1-24) to a checker count. */
function position(white: Record<number, number>, black: Record<number, number>, extra: Partial<Position> = {}): Position {
  const points = Array<number>(24).fill(0);
  for (const [point, total] of Object.entries(white)) points[Number(point) - 1] = total;
  for (const [point, total] of Object.entries(black)) points[24 - Number(point)] = -total;
  return { points, bar: [0, 0], off: [0, 0], ...extra };
}

/** A deterministic dice source that replays `rolls` in order. */
function dice(...rolls: number[]) {
  return () => {
    const next = rolls.shift();
    if (next === undefined) throw new Error("Out of scripted dice");
    return next;
  };
}

function play(state: BackgammonState, seat: Side, action: Parameters<typeof backgammon.onAction>[1], rolls: number[] = [], now = 0) {
  const context = createContext(now, dice(...rolls));
  return { state: backgammon.onAction(state, action, players[seat]!, context), events: context.events };
}

const keys = (steps: { from: number | "bar"; to: number | "off"; die: number }[]) =>
  steps.map(({ from, to, die }) => `${from}>${to}/${die}`).sort();

describe("backgammon rules", () => {
  test("the starting position has fifteen checkers each and 167 pips", () => {
    const start = startingPosition();
    expect(start.points.filter((count) => count > 0).reduce((a, b) => a + b, 0)).toBe(15);
    expect(start.points.filter((count) => count < 0).reduce((a, b) => a - b, 0)).toBe(15);
    expect(pipCount(start, 0)).toBe(167);
    expect(pipCount(start, 1)).toBe(167);
  });

  test("a checker on the bar must enter before anything else moves", () => {
    const board = position({ 13: 5, 6: 5 }, {}, { bar: [1, 0] });
    const steps = legalSteps(board, 0, [3, 5], [3, 5]);
    expect(steps.every(({ from }) => from === "bar")).toBe(true);
    expect(keys(steps)).toEqual(["bar>19/5", "bar>21/3"]);
  });

  test("entry is blocked on points the opponent holds", () => {
    // Black holds White's entry points 22 and 20 (dice 3 and 5).
    const board = position({ 13: 5 }, { 3: 2, 5: 2 }, { bar: [1, 0] });
    expect(legalSteps(board, 0, [3, 5], [3, 5])).toEqual([]);
  });

  test("a blot is hit and sent to the bar", () => {
    const board = position({ 13: 2 }, { 15: 1 });
    const hit = singleSteps(board, 0, 3).find(({ from, to }) => from === 12 && to === 9)!;
    expect(hit.hit).toBe(true);
    const after = applyStep(board, 0, hit);
    expect(after.points[9]).toBe(1);
    expect(after.bar).toEqual([0, 1]);
  });

  test("both dice must be used when some sequence allows it", () => {
    // A single checker on 24 with 6-5 blocked on 18 (6) but open via 19 (5) then 13 (6).
    const board = position({ 24: 1, 1: 14 }, { 7: 2 });
    const steps = legalSteps(board, 0, [6, 5], [6, 5]);
    // Playing the 6 first from 24 lands on 18, Black's 7-point, so only the 5 can start the full sequence.
    expect(keys(steps.filter(({ from }) => from === 23))).toEqual(["23>18/5"]);
  });

  test("the higher die is required when only one die can be played", () => {
    // White's last checker is on 24. Black holds White's 16-point, the only square reachable with both dice.
    const board = position({ 24: 1 }, { 9: 2 }, { off: [14, 0] });
    // With 6-2 from 24: the 6 reaches 18 and the 2 reaches 22, but the other die then lands on the blocked 16.
    const steps = legalSteps(board, 0, [6, 2], [6, 2]);
    expect(steps.length).toBeGreaterThan(0);
    expect(steps.every(({ die }) => die === 6)).toBe(true);
  });

  test("doubles give four moves", () => {
    const start = startingPosition();
    const memo = legalSteps(start, 0, [4, 4, 4, 4], [4, 4]);
    expect(memo.length).toBeGreaterThan(0);
  });

  test("bearing off needs every checker home", () => {
    expect(singleSteps(position({ 7: 1, 3: 14 }, {}), 0, 3).some(({ to }) => to === "off")).toBe(false);
    expect(singleSteps(position({ 6: 1, 3: 14 }, {}), 0, 3).some(({ to }) => to === "off")).toBe(true);
  });

  test("a higher die bears off from the farthest point only", () => {
    const board = position({ 4: 1, 2: 1 }, {}, { off: [13, 0] });
    const sixes = singleSteps(board, 0, 6).filter(({ to }) => to === "off").map(({ from }) => from);
    expect(sixes).toEqual([3]);
  });

  test("gammons and backgammons score more", () => {
    // Black's points 19-24 are White's home board.
    expect(gameMultiplier(position({}, { 20: 15 }, { off: [15, 0] }), 0)).toBe(3);
    expect(gameMultiplier(position({}, { 1: 15 }, { off: [15, 0] }), 0)).toBe(2);
    expect(gameMultiplier(position({}, { 1: 14 }, { off: [15, 1] }), 0)).toBe(1);
    expect(gameMultiplier(position({}, { 1: 14 }, { off: [15, 0], bar: [0, 1] }), 0)).toBe(3);
  });
});

describe("backgammon game", () => {
  test("the opening roll rerolls ties and the higher die starts with both dice", () => {
    const context = createContext(0, dice(3, 3, 2, 5));
    const state = backgammon.create({ matchLength: 1, cube: true }, players, context);
    expect(state.turn).toBe(1);
    expect(state.dice).toEqual([2, 5]);
    expect(state.phase).toBe("move");
    expect(context.events.map(({ type }) => type)).toEqual(["openingTie", "openingRoll"]);
  });

  test("moves are checked against the dice and the turn ends when every playable die is used", () => {
    let state = backgammon.create({ matchLength: 1, cube: false }, players, createContext(0, dice(6, 1)));
    expect(state.turn).toBe(0);
    expect(() => play(state, 0, { type: "move", from: 23, to: 20, die: 3 })).toThrow("not allowed");
    expect(() => play(state, 0, { type: "endTurn" })).toThrow("every die");
    state = play(state, 0, { type: "move", from: 12, to: 6, die: 6 }).state;
    expect(state).toMatchObject({ turn: 0, phase: "move", remaining: [1] });
    expect(backgammon.getView(state, { kind: "player", seat: 0 })).toMatchObject({ canUndo: true, canEndTurn: false });
    const completed = play(state, 0, { type: "move", from: 7, to: 6, die: 1 });
    state = completed.state;
    expect(state.points[6]).toBe(2);
    expect(completed.events.map(({ type }) => type)).toEqual(["move", "turnEnded"]);
    expect(state).toMatchObject({ turn: 1, phase: "roll", dice: null, remaining: [], moved: [], turnStart: null });
    expect(backgammon.getView(state, { kind: "player", seat: 0 })).toMatchObject({ canUndo: false, canEndTurn: false });
    expect(() => play(state, 0, { type: "undo" })).toThrow();
  });

  test("a turn also ends automatically when only unplayable dice remain", () => {
    const base = backgammon.create({ matchLength: 1, cube: false }, players, createContext(0, dice(6, 2)));
    const almost: BackgammonState = { ...base, ...position({ 24: 1 }, { 9: 2 }, { off: [14, 0] }), turn: 0, phase: "move", dice: [6, 2],
      remaining: [6, 2] };
    const { state, events } = play(almost, 0, { type: "move", from: 23, to: 17, die: 6 });
    expect(events.map(({ type }) => type)).toEqual(["move", "turnEnded"]);
    expect(state.points[17]).toBe(1);
    expect(state).toMatchObject({ turn: 1, phase: "roll", dice: null, remaining: [], moved: [], turnStart: null });
  });

  test("doubles hand over immediately after the fourth legal move", () => {
    const base = backgammon.create({ matchLength: 1, cube: false }, players, createContext(0, dice(3, 1)));
    let state: BackgammonState = { ...base, turn: 0, phase: "move", dice: [2, 2], remaining: [2, 2, 2, 2] };
    for (let move = 1; move <= 4; move++) {
      const [step] = backgammon.getView(state, { kind: "player", seat: 0 }).legalSteps;
      expect(step).toBeDefined();
      state = play(state, 0, { type: "move", from: step!.from, to: step!.to, die: step!.die }).state;
      if (move < 4) expect(state).toMatchObject({ turn: 0, phase: "move", remaining: Array(4 - move).fill(2) });
    }
    expect(state).toMatchObject({ turn: 1, phase: "roll", dice: null, remaining: [], moved: [] });
  });

  test("undo restores the position at the start of the turn", () => {
    const start = backgammon.create({ matchLength: 1, cube: false }, players, createContext(0, dice(6, 1)));
    const moved = play(start, 0, { type: "move", from: 12, to: 6, die: 6 }).state;
    const undone = play(moved, 0, { type: "undo" }).state;
    expect(undone.points).toEqual(start.points);
    expect(undone.remaining).toEqual([6, 1]);
  });

  test("spectators and the waiting player get no legal moves", () => {
    const state = backgammon.create({ matchLength: 1, cube: false }, players, createContext(0, dice(6, 1)));
    expect(backgammon.getView(state, { kind: "spectator" }).legalSteps).toEqual([]);
    expect(backgammon.getView(state, { kind: "player", seat: 1 }).legalSteps).toEqual([]);
    expect(backgammon.getView(state, { kind: "player", seat: 0 }).legalSteps.length).toBeGreaterThan(0);
  });

  test("a roll with no legal moves passes the turn", () => {
    const base = backgammon.create({ matchLength: 1, cube: false }, players, createContext(0, dice(6, 1)));
    const blocked: BackgammonState = { ...base, ...position({ 13: 15 }, { 16: 2, 18: 2 }, { bar: [0, 0] }), phase: "roll", turn: 0, dice: null, remaining: [] };
    const { state, events } = play(blocked, 0, { type: "roll" }, [4, 6]);
    expect(events.map(({ type }) => type)).toEqual(["roll", "noMoves"]);
    expect(state).toMatchObject({ turn: 1, phase: "roll" });
  });

  test("doubling: accepting passes the cube; refusing loses the current stake", () => {
    const base = backgammon.create({ matchLength: 5, cube: true }, players, createContext(0, dice(6, 1)));
    const ready: BackgammonState = { ...base, phase: "roll", turn: 0, dice: null, remaining: [] };
    const offered = play(ready, 0, { type: "double" }).state;
    expect(offered.phase).toBe("doubleOffered");
    expect(() => play(offered, 0, { type: "accept" })).toThrow();
    const accepted = play(offered, 1, { type: "accept" }).state;
    expect(accepted.cube).toEqual({ value: 2, owner: 1 });
    expect(() => play({ ...accepted, turn: 0 }, 0, { type: "double" })).toThrow("cannot double");

    const refused = play(offered, 1, { type: "refuse" }, [], 1000).state;
    expect(refused.scores).toEqual([1, 0]);
    expect(refused.phase).toBe("gameOver");
    expect(refused.nextGameAt).toBeGreaterThan(1000);
  });

  test("the Crawford game disables the cube once and only once", () => {
    const base = backgammon.create({ matchLength: 3, cube: true }, players, createContext(0, dice(6, 1)));
    const offered = play({ ...base, phase: "roll", turn: 0, dice: null, remaining: [], cube: { value: 2, owner: 0 } }, 0, { type: "double" }).state;
    const refused = play(offered, 1, { type: "refuse" }).state;
    expect(refused.scores).toEqual([2, 0]);
    expect(refused.crawford).toBe(true);
    const next = backgammon.onTick!(refused, createContext(refused.nextGameAt!, dice(5, 2)));
    expect(next.crawford).toBe(true);
    expect(backgammon.getView({ ...next, phase: "roll", turn: 1, dice: null, remaining: [] }, { kind: "player", seat: 1 }).canDouble).toBe(false);
    // After the Crawford game the cube is back.
    const after = backgammon.onTick!({ ...next, phase: "gameOver", scores: [2, 1], nextGameAt: 1, crawford: false }, createContext(1, dice(5, 2)));
    expect(after.crawford).toBe(false);
  });

  test("bearing off the last checker wins with gammon scoring and the cube", () => {
    const base = backgammon.create({ matchLength: 1, cube: true }, players, createContext(0, dice(6, 1)));
    const almost: BackgammonState = { ...base, ...position({ 1: 1 }, { 1: 15 }, { off: [14, 0] }), turn: 0, phase: "move", dice: [3, 2],
      remaining: [3, 2], cube: { value: 2, owner: 1 } };
    const steps = backgammon.getView(almost, { kind: "player", seat: 0 }).legalSteps;
    const step = steps.find(({ to }) => to === "off")!;
    const { state } = play(almost, 0, { type: "move", from: step.from, to: step.to, die: step.die });
    expect(state.phase).toBe("matchOver");
    expect(state.scores).toEqual([4, 0]);
    expect(backgammon.getResult(state)).toMatchObject({ winners: [0], reason: "gammon" });
  });

  test("resigning forfeits the match", () => {
    const state = backgammon.create({ matchLength: 5, cube: true }, players, createContext(0, dice(6, 1)));
    const resigned = play(state, 1, { type: "resign" }).state;
    expect(backgammon.getResult(resigned)).toMatchObject({ winners: [0], reason: "resignation" });
  });

  test("actions are validated before the rules see them", () => {
    expect(() => backgammon.validateAction({ type: "move", from: 24, to: 1, die: 3 })).toThrow();
    expect(() => backgammon.validateAction({ type: "move", from: "bar", to: "off", die: 7 })).toThrow();
    expect(() => backgammon.validateAction({ type: "teleport" })).toThrow();
    expect(backgammon.validateAction({ type: "move", from: "bar", to: 20, die: 4 })).toEqual({ type: "move", from: "bar", to: 20, die: 4 });
    expect(() => backgammon.validateSettings({ matchLength: 2 })).toThrow();
  });
});
