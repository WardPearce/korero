export type PieceType = "p" | "n" | "b" | "r" | "q" | "k";
export type Colour = "w" | "b";

/** The view the chess server sends. */
export interface ChessView {
  fen: string;
  whiteSeat: number;
  turn: Colour;
  history: string[];
  lastMove: { from: string; to: string } | null;
  check: string | null;
  legalMoves: { from: string; to: string; promotion?: PieceType; san: string }[];
  captured: { w: PieceType[]; b: PieceType[] };
  clock: { remaining: [number, number]; turnStartedAt: number; running: Colour | null; incrementMs: number } | null;
  drawOffer: Colour | null;
  claimable: { threefold: boolean; fiftyMove: boolean };
  outcome: { winner: Colour | null; reason: string } | null;
}

export type ChessAction =
  | { type: "move"; from: string; to: string; promotion?: "q" | "r" | "b" | "n" }
  | { type: "resign" | "offerDraw" | "acceptDraw" | "declineDraw" | "claimDraw" };

export const seatOf = (view: ChessView, colour: Colour) => colour === "w" ? view.whiteSeat : 1 - view.whiteSeat;
export const colourOf = (view: ChessView, seat: number): Colour => seat === view.whiteSeat ? "w" : "b";

export function chessTurn(view: unknown) {
  const state = view as ChessView;
  return state.outcome ? null : seatOf(state, state.turn);
}

/** Milliseconds left on a clock at `now` (server time). */
export function clockRemaining(view: ChessView, colour: Colour, now: number) {
  if (!view.clock) return null;
  const index = colour === "w" ? 0 : 1;
  const base = view.clock.remaining[index];
  return view.clock.running === colour ? Math.max(0, base - (now - view.clock.turnStartedAt)) : base;
}

export function formatClock(milliseconds: number) {
  const tenths = milliseconds < 10_000;
  const seconds = tenths ? milliseconds / 1000 : Math.ceil(milliseconds / 1000);
  const minutes = Math.floor(seconds / 60);
  const rest = seconds - minutes * 60;
  return tenths ? `${minutes}:${rest.toFixed(1).padStart(4, "0")}` : `${minutes}:${String(Math.floor(rest)).padStart(2, "0")}`;
}

/** Pieces on each square from a FEN board, keyed by square name such as `e4`. */
export function piecesFromFen(fen: string) {
  const pieces = new Map<string, { type: PieceType; colour: Colour }>();
  const rows = (fen.split(" ")[0] ?? "").split("/");
  rows.forEach((row, index) => {
    let file = 0;
    for (const char of row) {
      const empty = Number(char);
      if (empty) { file += empty; continue; }
      const colour: Colour = char === char.toUpperCase() ? "w" : "b";
      pieces.set(`${"abcdefgh"[file]}${8 - index}`, { type: char.toLowerCase() as PieceType, colour });
      file++;
    }
  });
  return pieces;
}
