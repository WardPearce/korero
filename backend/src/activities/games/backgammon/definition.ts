import { GamePayloadError, GameRuleError, type GameContext, type GameDefinition } from "../../types";
import { applyStep, checkersPerSide, diceToPlay, gameMultiplier, legalSteps, other, pipCount, startingPosition, type From, type Position,
  type Side, type Step, type To } from "./rules";

export interface BackgammonSettings {
  /** Points needed to win the match; 1 plays a single game. */
  matchLength: 1 | 3 | 5 | 7 | 9 | 11;
  /** Whether players may offer doubles. */
  cube: boolean;
}

export type BackgammonAction =
  | { type: "roll" | "double" | "accept" | "refuse" | "undo" | "endTurn" | "resign" }
  | { type: "move"; from: From; to: To; die: number };

export type BackgammonPhase = "roll" | "move" | "doubleOffered" | "gameOver" | "matchOver";

export interface GameOutcome { winner: Side; points: number; kind: "single" | "gammon" | "backgammon" | "refused" }

export interface BackgammonState extends Position {
  matchLength: number;
  cubeEnabled: boolean;
  turn: Side;
  phase: BackgammonPhase;
  /** The two dice rolled this turn. */
  dice: [number, number] | null;
  /** Dice not yet used this turn. */
  remaining: number[];
  /** The position when the turn's moves began, for undo. */
  turnStart: Position | null;
  moved: Step[];
  cube: { value: number; owner: Side | null };
  /** No doubling in the Crawford game. */
  crawford: boolean;
  crawfordPlayed: boolean;
  scores: [number, number];
  game: number;
  /** The opening roll that decided who starts the current game. */
  openingRoll: [number, number] | null;
  lastGame: GameOutcome | null;
  nextGameAt: number | null;
  matchWinner: Side | null;
  reason: string | null;
}

export interface BackgammonView extends Omit<BackgammonState, "turnStart"> {
  legalSteps: Step[];
  canDouble: boolean;
  canEndTurn: boolean;
  canUndo: boolean;
  pips: [number, number];
}

const matchOptions = [1, 3, 5, 7, 9, 11] as const;
/** How long a finished game stays on screen before the next one in a match starts. */
export const gamePauseMs = 3500;

function rollDie(context: GameContext) { return context.randomInt(1, 6); }

/** Sets up a game: the opening roll decides who starts, and that player moves with both opening dice. */
function newGame(base: Omit<BackgammonState, keyof Position | "turn" | "phase" | "dice" | "remaining" | "turnStart" | "moved" | "openingRoll" |
  "cube" | "lastGame" | "nextGameAt">, context: GameContext): BackgammonState {
  let first = rollDie(context);
  let second = rollDie(context);
  while (first === second) {
    context.emit({ type: "openingTie", dice: [first, second] });
    first = rollDie(context);
    second = rollDie(context);
  }
  const turn: Side = first > second ? 0 : 1;
  const dice: [number, number] = [first, second];
  context.emit({ type: "openingRoll", dice, starter: turn });
  const position = startingPosition();
  const state: BackgammonState = { ...base, ...position, turn, phase: "move", dice, remaining: [first, second], turnStart: position, moved: [],
    openingRoll: dice, cube: { value: 1, owner: null }, lastGame: null, nextGameAt: null };
  return passIfStuck(state, context);
}

/** Ends the turn as soon as no legal checker move remains, including when unplayable dice are left over. */
function passIfStuck(state: BackgammonState, context: GameContext): BackgammonState {
  if (state.phase !== "move" || legalSteps(state, state.turn, state.remaining, state.dice!).length) return state;
  if (state.moved.length) context.emit({ type: "turnEnded", seat: state.turn });
  else context.emit({ type: "noMoves", seat: state.turn, dice: state.dice });
  return { ...state, phase: "roll", turn: other(state.turn), dice: null, remaining: [], turnStart: null, moved: [] };
}

function position({ points, bar, off }: Position): Position {
  return { points, bar, off };
}

/** Scores a finished game and either ends the match or schedules the next game. */
function endGame(state: BackgammonState, outcome: GameOutcome, context: GameContext): BackgammonState {
  const scores: [number, number] = [...state.scores];
  scores[outcome.winner] += outcome.points;
  context.emit({ type: "gameOver", ...outcome });
  const done = scores[outcome.winner] >= state.matchLength;
  // The first game after either player reaches match point minus one is played without the cube.
  const matchPoint = state.matchLength - 1;
  const crawfordNext = !state.crawfordPlayed && state.matchLength > 1 && !done && scores.some((score) => score === matchPoint);
  return { ...state, scores, lastGame: outcome, phase: done ? "matchOver" : "gameOver", matchWinner: done ? outcome.winner : null,
    reason: done ? (state.matchLength > 1 ? "match" : outcome.kind) : null, crawford: crawfordNext, crawfordPlayed: state.crawfordPlayed || crawfordNext,
    nextGameAt: done ? null : context.now + gamePauseMs, dice: null, remaining: [], turnStart: null, moved: [] };
}

function canDouble(state: BackgammonState, side: Side) {
  return state.cubeEnabled && !state.crawford && state.phase === "roll" && state.turn === side && state.cube.value < 64 &&
    (state.cube.owner === null || state.cube.owner === side);
}

export const backgammon: GameDefinition<BackgammonState, BackgammonAction, BackgammonView, BackgammonSettings> = {
  id: "backgammon",
  version: 1,
  minPlayers: 2,
  maxPlayers: 2,
  metadata: {
    name: "Backgammon",
    description: "Race your fifteen checkers home with server-rolled dice, the doubling cube and match play.",
    category: "board",
    mode: "turnBased",
    spectators: true,
    settings: [
      { key: "matchLength", kind: "choice", options: matchOptions, default: 1 },
      { key: "cube", kind: "boolean", default: true },
    ],
  },

  validateSettings(input) {
    const { matchLength = 1, cube = true } = (input ?? {}) as Record<string, unknown>;
    if (!matchOptions.includes(matchLength as 1) || typeof cube !== "boolean") throw new GamePayloadError("Choose a supported match length.");
    return { matchLength: matchLength as BackgammonSettings["matchLength"], cube };
  },

  validateAction(input) {
    const action = (input ?? {}) as Record<string, unknown>;
    if (action.type === "move") {
      const { from, to, die } = action;
      const point = (value: unknown) => Number.isInteger(value) && (value as number) >= 0 && (value as number) <= 23;
      if (!(from === "bar" || point(from)) || !(to === "off" || point(to)) || !Number.isInteger(die) || (die as number) < 1 || (die as number) > 6) {
        throw new GamePayloadError();
      }
      return { type: "move", from: from as From, to: to as To, die: die as number };
    }
    if (["roll", "double", "accept", "refuse", "undo", "endTurn", "resign"].includes(action.type as string)) return { type: action.type as "roll" };
    throw new GamePayloadError();
  },

  create(settings, _players, context) {
    return newGame({ matchLength: settings.matchLength, cubeEnabled: settings.cube, crawford: false, crawfordPlayed: false, scores: [0, 0],
      game: 1, matchWinner: null, reason: null }, context);
  },

  onAction(state, action, player, context) {
    const side = player.seat as Side;
    if (action.type === "resign") {
      if (state.phase === "matchOver") throw new GameRuleError("The match is over.");
      return { ...state, phase: "matchOver", matchWinner: other(side), reason: "resignation", nextGameAt: null };
    }
    if (state.phase === "gameOver" || state.phase === "matchOver") throw new GameRuleError("Wait for the next game.");

    if (state.phase === "doubleOffered") {
      if (side === state.turn) throw new GameRuleError("Waiting for your opponent to answer the double.");
      if (action.type === "accept") {
        context.emit({ type: "doubleAccepted", seat: side, value: state.cube.value * 2 });
        return { ...state, phase: "roll", cube: { value: state.cube.value * 2, owner: side } };
      }
      if (action.type === "refuse") {
        context.emit({ type: "doubleRefused", seat: side });
        return endGame(state, { winner: state.turn, points: state.cube.value, kind: "refused" }, context);
      }
      throw new GameRuleError("Accept or refuse the double.");
    }

    if (side !== state.turn) throw new GameRuleError("It is not your turn.");
    switch (action.type) {
      case "double":
        if (!canDouble(state, side)) throw new GameRuleError("You cannot double now.");
        context.emit({ type: "doubleOffered", seat: side, value: state.cube.value * 2 });
        return { ...state, phase: "doubleOffered" };
      case "roll": {
        if (state.phase !== "roll") throw new GameRuleError("You have already rolled.");
        const dice: [number, number] = [rollDie(context), rollDie(context)];
        context.emit({ type: "roll", seat: side, dice });
        return passIfStuck({ ...state, phase: "move", dice, remaining: diceToPlay(dice), turnStart: position(state), moved: [] }, context);
      }
      case "move": {
        if (state.phase !== "move") throw new GameRuleError("Roll the dice first.");
        const step = legalSteps(state, side, state.remaining, state.dice!)
          .find(({ from, to, die }) => from === action.from && to === action.to && die === action.die);
        if (!step) throw new GameRuleError("That move is not allowed with these dice.");
        const next = applyStep(state, side, step);
        const remaining = [...state.remaining];
        remaining.splice(remaining.indexOf(step.die), 1);
        context.emit({ type: "move", seat: side, ...step });
        const moved = { ...state, ...next, remaining, moved: [...state.moved, step] };
        if (next.off[side] === checkersPerSide) {
          const multiplier = gameMultiplier(next, side);
          return endGame(moved, { winner: side, points: multiplier * state.cube.value, kind: (["single", "gammon", "backgammon"] as const)[multiplier - 1]! },
            context);
        }
        return passIfStuck(moved, context);
      }
      case "undo":
        if (state.phase !== "move" || !state.moved.length) throw new GameRuleError("There is nothing to undo.");
        context.emit({ type: "undo", seat: side });
        return { ...state, ...state.turnStart!, remaining: diceToPlay(state.dice!), moved: [] };
      case "endTurn":
        if (state.phase !== "move") throw new GameRuleError("Roll the dice first.");
        if (legalSteps(state, side, state.remaining, state.dice!).length) throw new GameRuleError("You must use every die you can.");
        context.emit({ type: "turnEnded", seat: side });
        return { ...state, phase: "roll", turn: other(side), dice: null, remaining: [], turnStart: null, moved: [] };
      default:
        throw new GameRuleError("That action is not available.");
    }
  },

  onLeave(state, player) {
    if (state.phase === "matchOver") return state;
    return { ...state, phase: "matchOver", matchWinner: other(player.seat as Side), reason: "abandoned", nextGameAt: null };
  },

  nextDeadline: (state) => state.phase === "gameOver" ? state.nextGameAt : null,

  onTick(state, context) {
    if (state.phase !== "gameOver" || state.nextGameAt === null || context.now < state.nextGameAt) return state;
    context.emit({ type: "newGame", game: state.game + 1, crawford: state.crawford });
    return newGame({ matchLength: state.matchLength, cubeEnabled: state.cubeEnabled, crawford: state.crawford, crawfordPlayed: state.crawfordPlayed,
      scores: state.scores, game: state.game + 1, matchWinner: null, reason: null }, context);
  },

  getView(state, viewer) {
    const { turnStart: _, ...view } = state;
    const mine = viewer.kind === "player" && viewer.seat === state.turn;
    const steps = mine && state.phase === "move" ? legalSteps(state, state.turn, state.remaining, state.dice!) : [];
    return { ...view, legalSteps: steps, canDouble: mine && canDouble(state, state.turn),
      canEndTurn: mine && state.phase === "move" && !steps.length, canUndo: mine && state.phase === "move" && state.moved.length > 0,
      pips: [pipCount(state, 0), pipCount(state, 1)] };
  },

  getResult(state) {
    if (state.phase !== "matchOver" || state.matchWinner === null) return null;
    return { winners: [state.matchWinner], draw: false, reason: state.reason ?? "match", scores: [...state.scores] };
  },
};
