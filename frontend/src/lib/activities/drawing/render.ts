import type { DrawingShape } from "korero-chat/source";
import { arrowEnds, normalized, strokeSize, textLines, type Rect, type Viewport } from "./geometry";

export interface DrawingSurface {
  background: string;
  grid: boolean;
}

interface StrokeSegment { x: number; y: number; endX: number; endY: number; width: number }

function* segments(shape: DrawingShape): Iterable<StrokeSegment> {
  const points = shape.points ?? [];
  for (let i = 0; i < points.length; i += 3) {
    const [x, y, pressure] = [points[i]!, points[i + 1]!, points[i + 2]!];
    const endX = points[i + 3] ?? x, endY = points[i + 4] ?? y;
    const width = strokeSize(shape.style, (pressure + (points[i + 5] ?? pressure)) / 2);
    yield { x, y, endX, endY, width };
  }
}

function drawShape(ctx: CanvasRenderingContext2D, shape: DrawingShape) {
  const { w, h, style, kind } = shape;
  ctx.save();
  ctx.translate(shape.x, shape.y);
  ctx.lineCap = "round";
  ctx.lineJoin = "round";
  ctx.lineWidth = style.width;
  ctx.strokeStyle = style.color;
  ctx.fillStyle = style.fill ?? style.color;
  if (shape.points) {
    // Composite the stroke once so overlapping segments keep the same highlighter opacity.
    ctx.strokeStyle = style.color;
    ctx.fillStyle = style.color;
    const path = new Path2D();
    for (const { x, y, endX, endY, width } of segments(shape)) {
      const r = width / 2;
      const direction = Math.atan2(endY - y, endX - x);
      const sideX = Math.sin(direction) * r, sideY = -Math.cos(direction) * r;
      path.moveTo(x + sideX, y + sideY);
      path.lineTo(endX + sideX, endY + sideY);
      path.arc(endX, endY, r, direction - Math.PI / 2, direction + Math.PI / 2);
      path.lineTo(x - sideX, y - sideY);
      path.arc(x, y, r, direction + Math.PI / 2, direction + Math.PI * 1.5);
      path.closePath();
    }
    ctx.globalAlpha = style.opacity;
    ctx.fill(path);
    ctx.restore();
    return;
  }
  ctx.globalAlpha = style.opacity;
  const box = normalized({ x: 0, y: 0, w, h });
  if (kind === "text" || kind === "sticky") {
    if (kind === "sticky") {
      ctx.fillStyle = style.fill ?? "#fff3a3";
      ctx.fillRect(box.x, box.y, box.w, box.h);
      if (style.outline) ctx.strokeRect(box.x, box.y, box.w, box.h);
    }
    ctx.beginPath();
    ctx.rect(box.x, box.y, box.w, box.h);
    ctx.clip();
    ctx.fillStyle = style.color;
    ctx.font = `${style.textSize}px sans-serif`;
    ctx.textBaseline = "top";
    textLines(shape).forEach((line, index) => ctx.fillText(line, box.x + 6, box.y + 4 + index * style.textSize * 1.25));
  } else {
    ctx.beginPath();
    if (kind === "line" || kind === "arrow") {
      ctx.moveTo(0, 0);
      ctx.lineTo(w, h);
      if (kind === "arrow") for (const endpoint of arrowEnds(w, h, style.width)) {
        ctx.moveTo(w, h);
        ctx.lineTo(endpoint.x, endpoint.y);
      }
      ctx.stroke();
    } else {
      if (kind === "ellipse") ctx.ellipse(box.x + box.w / 2, box.y + box.h / 2, box.w / 2, box.h / 2, 0, 0, Math.PI * 2);
      else ctx.rect(box.x, box.y, box.w, box.h);
      if (style.fill) ctx.fill();
      if (style.outline) ctx.stroke();
    }
  }
  ctx.restore();
}

export function paint(ctx: CanvasRenderingContext2D, width: number, height: number, view: Viewport,
  surface: DrawingSurface, shapes: Iterable<DrawingShape>) {
  ctx.fillStyle = surface.background;
  ctx.fillRect(0, 0, width, height);
  if (surface.grid) {
    let step = 32 * view.scale;
    while (step < 13) step *= 4;
    ctx.fillStyle = "#80808066";
    for (let x = view.x % step; x < width; x += step) {
      for (let y = view.y % step; y < height; y += step) ctx.fillRect(x, y, 1.5, 1.5);
    }
  }
  ctx.save();
  ctx.translate(view.x, view.y);
  ctx.scale(view.scale, view.scale);
  for (const shape of shapes) drawShape(ctx, shape);
  ctx.restore();
}

const xml = (value: string) => value.replace(/[\u0000-\u0008\u000b\u000c\u000e-\u001f\ufffe\uffff]/g, "")
  .replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;").replaceAll('"', "&quot;");

function svgShape(shape: DrawingShape, index: number) {
  const { x, y, w, h, style, kind } = shape;
  const box = normalized({ x: 0, y: 0, w, h });
  const rectangle = `x="${box.x}" y="${box.y}" width="${box.w}" height="${box.h}"`;
  const stroke = `stroke="${style.color}" stroke-width="${style.width}"`;
  let content: string;
  if (shape.points) {
    content = [...segments(shape)].map(({ x, y, endX, endY, width }) => x === endX && y === endY
      ? `<circle cx="${x}" cy="${y}" r="${width / 2}" fill="${style.color}"/>`
      : `<path d="M ${x} ${y} L ${endX} ${endY}" stroke="${style.color}" stroke-width="${width}"/>`).join("");
  } else if (kind === "text" || kind === "sticky") {
    const background = kind === "sticky" ? `<rect ${rectangle} fill="${style.fill ?? "#fff3a3"}" ${style.outline ? stroke : ""}/>` : "";
    const text = textLines(shape).map((line, index) => `<text x="${box.x + 6}" y="${box.y + 4 + style.textSize * (0.85 + index * 1.25)}">${xml(line)}</text>`).join("");
    content = `${background}<clipPath id="text-${index}"><rect ${rectangle}/></clipPath><g clip-path="url(#text-${index})" fill="${style.color}" font-family="sans-serif" font-size="${style.textSize}">${text}</g>`;
  } else if (kind === "line" || kind === "arrow") {
    const tips = kind === "arrow" ? arrowEnds(w, h, style.width).map(({ x, y }) => `M ${w} ${h} L ${x} ${y}`).join(" ") : "";
    content = `<path d="M 0 0 L ${w} ${h} ${tips}" fill="none" ${stroke}/>`;
  } else {
    const fill = `fill="${style.fill ?? "none"}" ${style.outline ? stroke : ""}`;
    content = kind === "ellipse" ? `<ellipse cx="${box.x + box.w / 2}" cy="${box.y + box.h / 2}" rx="${box.w / 2}" ry="${box.h / 2}" ${fill}/>`
      : `<rect ${rectangle} ${fill}/>`;
  }
  return `<g transform="translate(${x} ${y})" opacity="${style.opacity}" stroke-linecap="round" stroke-linejoin="round">${content}</g>`;
}

export function svgBoard(box: Rect, surface: DrawingSurface, shapes: readonly DrawingShape[]) {
  const grid = surface.grid ? `<defs><pattern id="grid" width="32" height="32" patternUnits="userSpaceOnUse"><circle cx="0" cy="0" r="1" fill="#808080" opacity=".4"/><circle cx="32" cy="32" r="1" fill="#808080" opacity=".4"/></pattern></defs><rect x="${box.x}" y="${box.y}" width="${box.w}" height="${box.h}" fill="url(#grid)"/>` : "";
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${box.x} ${box.y} ${box.w} ${box.h}"><rect x="${box.x}" y="${box.y}" width="${box.w}" height="${box.h}" fill="${surface.background}"/>${grid}${shapes.map(svgShape).join("")}</svg>`;
}

export function pngBoard(box: Rect, surface: DrawingSurface, shapes: readonly DrawingShape[]) {
  const scale = Math.min(2, 4096 / Math.max(box.w, box.h));
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, Math.ceil(box.w * scale));
  canvas.height = Math.max(1, Math.ceil(box.h * scale));
  const ctx = canvas.getContext("2d");
  if (!ctx) return Promise.resolve(null);
  paint(ctx, canvas.width, canvas.height, { scale, x: -box.x * scale, y: -box.y * scale }, surface, shapes);
  return new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, "image/png"));
}
