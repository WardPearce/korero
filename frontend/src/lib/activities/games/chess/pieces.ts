import type { Colour, PieceType } from "./status";

/**
 * Chess piece artwork, drawn on a 24-unit grid and filled at runtime, so no image files are needed.
 * The silhouettes are adapted from the Lucide chess icons (ISC licence; see THIRD_PARTY_NOTICES.md).
 */
const base = "M5 20a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2v1a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1z";

const shapes: Record<PieceType, { fill: string[]; circles?: [number, number, number][]; details?: string[] }> = {
  p: { fill: [base, "M8 18 9.4 10.4h5.2L16 18Z", "M7.4 9.2h9.2a.8.8 0 0 1 0 1.6H7.4a.8.8 0 0 1 0-1.6Z"], circles: [[12, 6, 3.6]] },
  r: { fill: [base, "M7 18 8 9h8l1 9Z", "M6 2h2.2v2H10V2h4v2h1.8V2H18v5a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2Z"] },
  n: { fill: [base, "M16.5 18c1-2 2.5-5 2.5-9a7 7 0 0 0-7-7H6.635a1 1 0 0 0-.768 1.64L7 5l-2.32 5.802a2 2 0 0 0 .95 2.526l2.87 1.456L7 18Z"],
    circles: [[10.2, 6.2, 0.9]], details: ["m15 5 1.4-1.4", "m17 8 1.5-1.5"] },
  b: { fill: [base, "M15 18c1.5-.615 3-2.461 3-4.923C18 8.769 14.5 4.462 12 2 9.5 4.462 6 8.77 6 13.077 6 15.539 7.5 17.385 9 18Z"],
    circles: [[12, 2, 1.3]], details: ["m15.5 7.5-2.5 2.5"] },
  q: { fill: [base, "M6.5 18 3.6 9l4.9 1.8L11.2 5h1.6l2.7 5.8L20.4 9l-2.9 9Z"], circles: [[12, 3.6, 1.8], [20, 7, 1.7], [4, 7, 1.7]] },
  k: { fill: [base, "M6.7 18l-1-1C4.35 15.682 3 14.09 3 12a5 5 0 0 1 4.95-5c1.584 0 2.7.455 4.05 1.818C13.35 7.455 14.466 7 16.05 7A5 5 0 0 1 21 12c0 2.082-1.359 3.673-2.7 5l-1 1Z"],
    details: ["M9.8 3.8h4.4", "M12 1.6v5.4"] },
};

const palette: Record<Colour, { fill: string; line: string }> = {
  w: { fill: "#f6f2e8", line: "#26292d" },
  b: { fill: "#2b2e33", line: "#ece7da" },
};

/** Draws one piece onto a new canvas `size` pixels square. */
export function drawPiece(type: PieceType, colour: Colour, size: number) {
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = size;
  const context = canvas.getContext("2d");
  if (!context) return canvas;
  const scale = size / 24;
  // A margin keeps the outline inside the canvas.
  context.translate(size * 0.06, size * 0.06);
  context.scale(scale * 0.88, scale * 0.88);
  const { fill, line } = palette[colour];
  context.lineJoin = "round";
  context.lineCap = "round";
  context.lineWidth = 1.15;
  context.fillStyle = fill;
  context.strokeStyle = line;
  const shape = shapes[type];
  for (const path of shape.fill) {
    const outline = new Path2D(path);
    context.fill(outline);
    context.stroke(outline);
  }
  for (const [x, y, radius] of shape.circles ?? []) {
    const circle = new Path2D();
    circle.arc(x, y, radius, 0, Math.PI * 2);
    // The knight's eye is drawn in the outline colour.
    context.fillStyle = type === "n" ? line : fill;
    context.fill(circle);
    if (type !== "n") context.stroke(circle);
  }
  for (const detail of shape.details ?? []) context.stroke(new Path2D(detail));
  return canvas;
}

export const pieceKey = (type: PieceType, colour: Colour) => `chess-${colour}${type}`;
