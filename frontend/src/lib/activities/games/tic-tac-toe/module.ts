import * as Phaser from "phaser";
import { soundBank } from "../../audio/shared-sounds";
import { bindScene, drawHighlights, fitGrid, GridBoard, InputLock, outcomeSound, turnArrived, type SceneData } from "../../phaser/board";
import type { ActivityUpdate, SceneContext } from "../../phaser/bridge";
import type { BoardTheme } from "../../phaser/theme";
import { ticTacToeTurn, type TicTacToeAction, type TicTacToeView } from "./status";

/**
 * Tic-tac-toe is the reference game: a scene that draws the server's view, sends one kind of action and plays
 * sounds for live events. Everything else (lobby, seats, results, audio routing) comes from the framework.
 */

export const sounds = soundBank({
  placeX: (kit) => { kit.wood("E4", 0.07, 0, 0.6); kit.tone("E5", 0.05, 0.01, 0.15); },
  placeO: (kit) => { kit.wood("A3", 0.09, 0, 0.6); kit.tone("A4", 0.06, 0.01, 0.15); },
  roundStart: (kit) => { kit.tone("C5", 0.06, 0, 0.25); kit.tone("E5", 0.08, 0.07, 0.25); },
  roundWon: (kit) => { kit.bell("G5", 0.18, 0, 0.25); kit.bell("C6", 0.3, 0.09, 0.25); },
  roundLost: (kit) => { kit.bell("E5", 0.18, 0, 0.22); kit.bell("C5", 0.3, 0.09, 0.22); },
});

type View = TicTacToeView;
type Context = SceneContext<View, TicTacToeAction>;

class TicTacToeScene extends Phaser.Scene {
  private context!: Context;
  private ratio = 1;
  private grid = new GridBoard(fitGrid({ x: 0, y: 0, width: 1, height: 1 }, 3, 3), 3, 3);
  private lines!: Phaser.GameObjects.Graphics;
  private highlights!: Phaser.GameObjects.Graphics;
  private marks!: Phaser.GameObjects.Graphics;
  private winLine!: Phaser.GameObjects.Graphics;
  private readonly lock = new InputLock();
  /** A square tapped but not yet confirmed by the server, drawn faintly. */
  private pending: number | null = null;
  private hover: number | null = null;
  /** How far the newest mark and the winning line have been drawn, 0-1, for their entrance animations. */
  private reveal = { cell: -1, mark: 1, line: 1 };

  constructor() { super("board"); }

  init(data: SceneData<View, TicTacToeAction>) {
    this.context = data.context;
    this.ratio = data.pixelRatio;
  }

  create() {
    this.lines = this.add.graphics();
    this.highlights = this.add.graphics();
    this.marks = this.add.graphics();
    this.winLine = this.add.graphics();
    const view = this.view;
    this.previousTurn = view ? ticTacToeTurn(view) : null;
    this.layout(this.scale.width, this.scale.height);
    this.input.on("pointerdown", (pointer: Phaser.Input.Pointer) => this.tap(pointer));
    this.input.on("pointermove", (pointer: Phaser.Input.Pointer) => this.point(pointer));
    this.input.on("gameout", () => { this.hover = null; this.render(); });
    bindScene(this, this.context, {
      update: (update) => this.receive(update),
      theme: () => this.render(),
      resize: (width, height) => this.layout(width, height),
    });
  }

  private get view() { return this.context.detail().view; }
  private get theme(): BoardTheme { return this.context.theme(); }

  private myTurn() {
    const view = this.view;
    return Boolean(view && this.context.seat !== null && this.context.detail().you.controlling && ticTacToeTurn(view) === this.context.seat);
  }

  private layout(width: number, height: number) {
    this.ratio = (this.registry.get("pixelRatio") as number | undefined) ?? this.ratio;
    this.grid.layout = fitGrid({ x: 0, y: 0, width, height }, 3, 3, 16 * this.ratio);
    this.render();
  }

  private cellAt(pointer: Phaser.Input.Pointer) {
    const cell = this.grid.cellAt(pointer.x, pointer.y);
    return cell ? cell.row * 3 + cell.column : null;
  }

  private point(pointer: Phaser.Input.Pointer) {
    const cell = this.myTurn() ? this.cellAt(pointer) : null;
    const next = cell !== null && this.view?.board[cell] === null ? cell : null;
    if (next === this.hover) return;
    this.hover = next;
    this.render();
  }

  private tap(pointer: Phaser.Input.Pointer) {
    const view = this.view;
    const cell = this.cellAt(pointer);
    if (!view || cell === null || this.lock.locked || !this.myTurn() || view.board[cell] !== null) return;
    this.context.sound("select");
    this.pending = cell;
    this.render();
    const release = this.lock.hold();
    void this.context.submit({ type: "place", cell }).finally(() => {
      release();
      this.pending = null;
      this.render();
    });
  }

  private receive({ detail, events, live }: ActivityUpdate<View>) {
    const previousTurn = this.previousTurn;
    this.previousTurn = detail.view ? ticTacToeTurn(detail.view) : null;
    if (live) {
      for (const event of events) {
        if (event.type === "place") {
          this.context.sound(event.mark === 0 ? "placeX" : "placeO");
          this.animate("mark", event.cell as number);
        } else if (event.type === "roundOver") {
          const winner = event.winner as number | null;
          if (event.line) this.animate("line");
          const lost = winner !== null && detail.you.seat !== null && winner !== detail.you.seat;
          if (!detail.result) this.context.sound(winner === null ? "draw" : lost ? "roundLost" : "roundWon");
        } else if (event.type === "round" && (event.round as number) > 1) this.context.sound("roundStart");
        else if (event.type === "started") this.context.sound("gameStart");
        else if (event.type === "finished") {
          const sound = outcomeSound(detail);
          if (sound) this.context.sound(sound);
        }
      }
      if (!detail.result && turnArrived(previousTurn, this.previousTurn, detail.you.seat)) this.context.sound("turn");
    } else this.reveal = { cell: -1, mark: 1, line: 1 };
    this.render();
  }

  private previousTurn: number | null = null;

  private animate(part: "mark" | "line", cell = -1) {
    if (this.theme.reducedMotion) return;
    if (part === "mark") this.reveal.cell = cell;
    this.reveal[part] = 0;
    this.tweens.add({ targets: this.reveal, [part]: 1, duration: part === "mark" ? 180 : 320, ease: "Cubic.easeOut",
      onUpdate: () => this.render(), onComplete: () => this.render() });
  }

  private render() {
    const view = this.view;
    const theme = this.theme;
    const { x, y, width, cell } = this.grid.layout;
    const stroke = Math.max(2, 4 * this.ratio);
    this.lines.clear().lineStyle(stroke, theme.border, 1);
    for (const offset of [1, 2]) {
      this.lines.lineBetween(x + offset * cell, y + cell * 0.08, x + offset * cell, y + width - cell * 0.08);
      this.lines.lineBetween(x + cell * 0.08, y + offset * cell, x + width - cell * 0.08, y + offset * cell);
    }
    const last = view?.lastCell ?? null;
    drawHighlights(this.highlights, [
      ...(last !== null && !view?.roundOver ? [{ ...this.center(last), style: "last" as const }] : []),
      ...(this.hover !== null && this.pending === null ? [{ ...this.center(this.hover), style: "hover" as const }] : []),
    ], cell * 0.9, theme, this.ratio);

    this.marks.clear();
    view?.board.forEach((mark, index) => {
      if (mark === null) return;
      const progress = index === this.reveal.cell ? this.reveal.mark : 1;
      this.drawMark(mark, index, progress, 1);
    });
    if (this.pending !== null && view && view.board[this.pending] === null) this.drawMark(view.turn, this.pending, 1, 0.4);

    this.winLine.clear();
    const line = view?.roundOver?.line;
    if (line) {
      const from = this.center(line[0]!);
      const to = this.center(line[2]!);
      const progress = this.reveal.line;
      this.winLine.lineStyle(Math.max(4, cell * 0.08), theme.success, 0.9)
        .lineBetween(from.x, from.y, from.x + (to.x - from.x) * progress, from.y + (to.y - from.y) * progress);
    }
  }

  private center(index: number) {
    return this.grid.center(index % 3, Math.floor(index / 3));
  }

  /** X is two strokes in the primary colour; O is a ring in the accent colour, so the marks differ by shape and colour. */
  private drawMark(mark: 0 | 1, index: number, progress: number, alpha: number) {
    const { x, y } = this.center(index);
    const size = this.grid.layout.cell * 0.28;
    const width = Math.max(4, this.grid.layout.cell * 0.1);
    if (mark === 0) {
      this.marks.lineStyle(width, this.theme.primary, alpha);
      const first = Math.min(1, progress * 2);
      const second = Math.max(0, progress * 2 - 1);
      this.marks.lineBetween(x - size, y - size, x - size + 2 * size * first, y - size + 2 * size * first);
      if (second > 0) this.marks.lineBetween(x + size, y - size, x + size - 2 * size * second, y - size + 2 * size * second);
    } else {
      this.marks.lineStyle(width, this.theme.accent, alpha);
      this.marks.beginPath();
      this.marks.arc(x, y, size, -Math.PI / 2, -Math.PI / 2 + Math.PI * 2 * progress, false);
      this.marks.strokePath();
    }
  }
}

export const Scene = TicTacToeScene;
