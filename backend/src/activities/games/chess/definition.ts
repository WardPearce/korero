import { Chess, SQUARES, type Color, type PieceSymbol, type Square } from "chess.js";
import { GamePayloadError, GameRuleError, type GameContext, type GameDefinition, type GamePlayer } from "../../types";
import { canMate, halfmoveClock, maxPlies, opponent, positionKey, recordOf, type MoveRecord } from "./rules";

export interface ChessSettings {
  /** Minutes on each clock; 0 plays without clocks. */
  minutes: 0 | 1 | 3 | 5 | 10 | 15 | 30;
  /** Seconds added after each move. */
  increment: 0 | 1 | 2 | 3 | 5 | 10;
  /** Who plays White in the first game. Later games at the same table swap colours. */
  colours: "random" | "firstSeat" | "secondSeat";
}

export type ChessAction =
  | { type: "move"; from: Square; to: Square; promotion?: "q" | "r" | "b" | "n" }
  | { type: "resign" | "offerDraw" | "acceptDraw" | "declineDraw" | "claimDraw" };

export type ChessOutcome = { winner: Color | null; reason: string };

export interface ChessState {
  fen: string;
  /** The seat playing White. */
  whiteSeat: number;
  moves: MoveRecord[];
  /** How many times each position has occurred, for repetition rules. */
  positions: Record<string, number>;
  clock: { initialMs: number; incrementMs: number } | null;
  /** Milliseconds left for White and Black when the current turn began. */
  remaining: [number, number];
  turnStartedAt: number;
  drawOffer: Color | null;
  outcome: ChessOutcome | null;
}

export interface ChessView {
  fen: string;
  whiteSeat: number;
  turn: Color;
  /** Standard algebraic notation for every move. */
  history: string[];
  lastMove: { from: Square; to: Square } | null;
  check: Square | null;
  /** Legal moves, only for the player whose turn it is. */
  legalMoves: { from: Square; to: Square; promotion?: PieceSymbol; san: string }[];
  /** Pieces each side has captured. */
  captured: { w: PieceSymbol[]; b: PieceSymbol[] };
  clock: { remaining: [number, number]; turnStartedAt: number; running: Color | null; incrementMs: number } | null;
  drawOffer: Color | null;
  claimable: { threefold: boolean; fiftyMove: boolean };
  outcome: ChessOutcome | null;
}

const minuteOptions = [0, 1, 3, 5, 10, 15, 30] as const;
const incrementOptions = [0, 1, 2, 3, 5, 10] as const;
const colourOptions = ["random", "firstSeat", "secondSeat"] as const;
const squares = new Set<string>(SQUARES);
const promotions = new Set(["q", "r", "b", "n"]);
const colourIndex = (color: Color) => color === "w" ? 0 : 1;

function seatColour(state: ChessState, seat: number): Color {
  return seat === state.whiteSeat ? "w" : "b";
}

/** Ends the game when the side to move flagged, before anything else happens. */
function flagged(state: ChessState, now: number) {
  if (!state.clock || state.outcome) return state;
  const turn = new Chess(state.fen).turn();
  const left = state.remaining[colourIndex(turn)] - (now - state.turnStartedAt);
  if (left > 0) return state;
  const remaining: [number, number] = [...state.remaining];
  remaining[colourIndex(turn)] = 0;
  const winner = opponent(turn);
  const outcome = canMate(new Chess(state.fen), winner) ? { winner, reason: "timeout" } : { winner: null, reason: "timeoutVsInsufficientMaterial" };
  return { ...state, remaining, turnStartedAt: now, outcome };
}

function playMove(state: ChessState, action: Extract<ChessAction, { type: "move" }>, colour: Color, context: GameContext): ChessState {
  const chess = new Chess(state.fen);
  if (chess.turn() !== colour) throw new GameRuleError("It is not your turn.");
  const candidates = chess.moves({ verbose: true }).filter((move) => move.from === action.from && move.to === action.to);
  if (!candidates.length) throw new GameRuleError("That move is not legal.");
  if (candidates.some((move) => move.promotion) && !action.promotion) throw new GameRuleError("Choose a piece to promote to.");
  const move = chess.move({ from: action.from, to: action.to, promotion: action.promotion });
  const fen = chess.fen();
  const key = positionKey(fen);
  const positions = { ...state.positions, [key]: (state.positions[key] ?? 0) + 1 };
  const remaining: [number, number] = [...state.remaining];
  if (state.clock) {
    const index = colourIndex(colour);
    remaining[index] = remaining[index] - (context.now - state.turnStartedAt) + state.clock.incrementMs;
  }
  const record = recordOf(move);
  const moves = [...state.moves, record];
  const checkmate = chess.isCheckmate();
  context.emit({ type: "move", san: move.san, from: move.from, to: move.to, color: colour, piece: move.piece,
    capture: Boolean(move.captured), castle: move.isKingsideCastle() || move.isQueensideCastle(), enPassant: move.isEnPassant(),
    promotion: move.promotion ?? null, check: chess.inCheck(), mate: checkmate });

  let outcome: ChessOutcome | null = null;
  if (checkmate) outcome = { winner: colour, reason: "checkmate" };
  else if (chess.isStalemate()) outcome = { winner: null, reason: "stalemate" };
  else if (chess.isInsufficientMaterial()) outcome = { winner: null, reason: "insufficientMaterial" };
  else if (positions[key]! >= 5) outcome = { winner: null, reason: "fivefoldRepetition" };
  else if (halfmoveClock(fen) >= 150) outcome = { winner: null, reason: "seventyFiveMoveRule" };
  else if (moves.length >= maxPlies) outcome = { winner: null, reason: "moveLimit" };
  // A move answers a pending draw offer from the opponent by declining it.
  const drawOffer = state.drawOffer === colour ? colour : null;
  return { ...state, fen, positions, moves, remaining, turnStartedAt: context.now, drawOffer, outcome };
}

export const chess: GameDefinition<ChessState, ChessAction, ChessView, ChessSettings> = {
  id: "chess",
  version: 1,
  minPlayers: 2,
  maxPlayers: 2,
  metadata: {
    name: "Chess",
    description: "Classic chess with optional clocks, draw offers and every FIDE draw rule.",
    category: "board",
    mode: "turnBased",
    spectators: true,
    settings: [
      { key: "minutes", kind: "choice", options: minuteOptions, default: 10 },
      { key: "increment", kind: "choice", options: incrementOptions, default: 0 },
      { key: "colours", kind: "choice", options: colourOptions, default: "random" },
    ],
  },

  validateSettings(input) {
    const { minutes = 10, increment = 0, colours = "random" } = (input ?? {}) as Record<string, unknown>;
    if (!minuteOptions.includes(minutes as 0) || !incrementOptions.includes(increment as 0) || !colourOptions.includes(colours as "random")) {
      throw new GamePayloadError("Choose a supported time control.");
    }
    return { minutes, increment, colours } as ChessSettings;
  },

  validateAction(input) {
    const action = (input ?? {}) as Record<string, unknown>;
    if (action.type === "move") {
      const { from, to, promotion } = action;
      if (typeof from !== "string" || typeof to !== "string" || !squares.has(from) || !squares.has(to) ||
          (promotion !== undefined && (typeof promotion !== "string" || !promotions.has(promotion)))) throw new GamePayloadError();
      return { type: "move", from: from as Square, to: to as Square, ...(promotion ? { promotion: promotion as "q" } : {}) };
    }
    if (["resign", "offerDraw", "acceptDraw", "declineDraw", "claimDraw"].includes(action.type as string)) {
      return { type: action.type as "resign" };
    }
    throw new GamePayloadError();
  },

  create(settings, _players, context, previous) {
    const whiteSeat = previous ? 1 - previous.state.whiteSeat
      : settings.colours === "firstSeat" ? 0 : settings.colours === "secondSeat" ? 1 : context.randomInt(0, 1);
    const fen = new Chess().fen();
    const initialMs = settings.minutes * 60_000;
    return { fen, whiteSeat, moves: [], positions: { [positionKey(fen)]: 1 },
      clock: initialMs ? { initialMs, incrementMs: settings.increment * 1000 } : null,
      remaining: [initialMs, initialMs], turnStartedAt: context.now, drawOffer: null, outcome: null };
  },

  onAction(current, action, player, context) {
    const state = flagged(current, context.now);
    if (state.outcome) {
      if (state !== current) return state;
      throw new GameRuleError("The game is over.");
    }
    const colour = seatColour(state, player.seat);
    switch (action.type) {
      case "move": return playMove(state, action, colour, context);
      case "resign": return { ...state, outcome: { winner: opponent(colour), reason: "resignation" } };
      case "offerDraw":
        if (state.drawOffer === colour) return state;
        if (state.drawOffer === opponent(colour)) return { ...state, outcome: { winner: null, reason: "agreement" } };
        context.emit({ type: "drawOffered", color: colour });
        return { ...state, drawOffer: colour };
      case "acceptDraw":
        if (state.drawOffer !== opponent(colour)) throw new GameRuleError("There is no draw offer to accept.");
        return { ...state, outcome: { winner: null, reason: "agreement" } };
      case "declineDraw":
        if (state.drawOffer !== opponent(colour)) return state;
        context.emit({ type: "drawDeclined", color: colour });
        return { ...state, drawOffer: null };
      case "claimDraw": {
        const fen = state.fen;
        if ((state.positions[positionKey(fen)] ?? 0) >= 3) return { ...state, outcome: { winner: null, reason: "threefoldRepetition" } };
        if (halfmoveClock(fen) >= 100) return { ...state, outcome: { winner: null, reason: "fiftyMoveRule" } };
        throw new GameRuleError("A draw cannot be claimed in this position.");
      }
    }
  },

  onLeave(state, player: GamePlayer) {
    if (state.outcome) return state;
    return { ...state, outcome: { winner: opponent(seatColour(state, player.seat)), reason: "abandoned" } };
  },

  nextDeadline(state) {
    if (!state.clock || state.outcome) return null;
    const turn = state.fen.split(" ")[1] === "w" ? 0 : 1;
    return state.turnStartedAt + state.remaining[turn];
  },

  onTick(state, context) {
    return flagged(state, context.now);
  },

  getView(state, viewer) {
    const game = new Chess(state.fen);
    const turn = game.turn();
    const playerToMove = viewer.kind === "player" && seatColour(state, viewer.seat) === turn && !state.outcome;
    const captured = { w: [] as PieceSymbol[], b: [] as PieceSymbol[] };
    for (const move of state.moves) if (move.captured) captured[move.color].push(move.captured);
    const last = state.moves.at(-1);
    const kingSquare = game.inCheck() ? game.findPiece({ type: "k", color: turn })[0] ?? null : null;
    return {
      fen: state.fen,
      whiteSeat: state.whiteSeat,
      turn,
      history: state.moves.map(({ san }) => san),
      lastMove: last ? { from: last.from, to: last.to } : null,
      check: kingSquare,
      legalMoves: playerToMove ? game.moves({ verbose: true }).map(({ from, to, promotion, san }) => ({ from, to, san, ...(promotion ? { promotion } : {}) })) : [],
      captured,
      clock: state.clock ? { remaining: state.remaining, turnStartedAt: state.turnStartedAt, running: state.outcome ? null : turn,
        incrementMs: state.clock.incrementMs } : null,
      drawOffer: state.drawOffer,
      claimable: { threefold: (state.positions[positionKey(state.fen)] ?? 0) >= 3, fiftyMove: halfmoveClock(state.fen) >= 100 },
      outcome: state.outcome,
    };
  },

  getResult(state) {
    if (!state.outcome) return null;
    const { winner, reason } = state.outcome;
    if (!winner) return { winners: [], draw: true, reason };
    return { winners: [winner === "w" ? state.whiteSeat : 1 - state.whiteSeat], draw: false, reason };
  },
};
