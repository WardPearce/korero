import { Chess, type Color, type PieceSymbol, type Square } from "chess.js";

/**
 * Chess rules beyond what chess.js decides on its own. chess.js validates moves and detects mate, stalemate and
 * basic insufficient material; this module adds the FIDE repetition and move-count rules and the timeout rule.
 *
 * - Threefold repetition and the fifty-move rule are claims (Article 9.2, 9.3).
 * - Fivefold repetition and the seventy-five-move rule end the game automatically (Article 9.6).
 * - A flag fall loses unless the opponent cannot checkmate by any series of legal moves, which is a draw (Article 6.9).
 */

/** Positions repeat when the same side is to move with the same pieces, castling rights and en passant chance (Article 9.2.2). */
export function positionKey(fen: string) {
  // chess.js writes the en passant square only when a capture there is legal, as FIDE requires.
  return fen.split(" ").slice(0, 4).join(" ");
}

export const halfmoveClock = (fen: string) => Number(fen.split(" ")[4] ?? 0);

export const opponent = (color: Color): Color => color === "w" ? "b" : "w";

type Placed = { type: PieceSymbol; color: Color; square: Square };

function pieces(chess: Chess) {
  return chess.board().flat().filter((piece): piece is Placed => piece !== null);
}

const squareShade = (square: Square) => (square.charCodeAt(0) - 97 + Number(square[1])) % 2;

/**
 * Whether `color` could still checkmate with some series of legal moves, for deciding a flag fall. Follows the
 * approach Lichess uses for timeouts: a lone king never can; a lone knight can only against pieces that could block
 * their own king; bishops on one shade need the opponent to have a pawn, knight or opposite-shade bishop.
 * Locked pawn structures that can never be broken are not detected, so those positions count as winnable.
 */
export function canMate(chess: Chess, color: Color) {
  const all = pieces(chess);
  const own = all.filter((piece) => piece.color === color && piece.type !== "k");
  const theirs = all.filter((piece) => piece.color !== color && piece.type !== "k");
  if (own.some((piece) => piece.type === "p" || piece.type === "r" || piece.type === "q")) return true;
  if (!own.length) return false;
  const knights = own.filter((piece) => piece.type === "n");
  const bishops = own.filter((piece) => piece.type === "b");
  if (knights.length + bishops.length >= 2 && !(knights.length === 0 && new Set(bishops.map(({ square }) => squareShade(square))).size === 1)) return true;
  if (knights.length === 1 && !bishops.length) return theirs.some((piece) => piece.type !== "q");
  // Bishops all on one shade.
  const shade = squareShade(bishops[0]!.square);
  return theirs.some((piece) => piece.type === "p" || piece.type === "n" || (piece.type === "b" && squareShade(piece.square) !== shade));
}

/** Plies after which the game is drawn regardless, which keeps game state bounded. FIDE's own limits end games far sooner in practice. */
export const maxPlies = 1200;

export type MoveRecord = { san: string; from: Square; to: Square; color: Color; piece: PieceSymbol; captured?: PieceSymbol;
  promotion?: PieceSymbol; flags: string };

/** The record kept for every played move. */
export function recordOf(move: { san: string; from: Square; to: Square; color: Color; piece: PieceSymbol; captured?: PieceSymbol;
  promotion?: PieceSymbol; flags: string }): MoveRecord {
  const { san, from, to, color, piece, captured, promotion, flags } = move;
  return { san, from, to, color, piece, flags, ...(captured ? { captured } : {}), ...(promotion ? { promotion } : {}) };
}
