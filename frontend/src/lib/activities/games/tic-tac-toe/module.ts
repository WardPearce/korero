import * as Phaser from "phaser";
import { soundBank } from "../../audio/shared-sounds";
import { bindScene, drawHighlights, fitGrid, GridBoard, InputLock, outcomeSound, turnArrived, type SceneData } from "../../phaser/board";
import type { ActivityUpdate, SceneContext } from "../../phaser/bridge";
import { cssColor, type BoardTheme } from "../../phaser/theme";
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
type Mark = 0 | 1;
type Drag = { pointerId: number; mark: Mark; origin: "dock" | "board"; startX: number; startY: number; moved: boolean; x: number; y: number };

class TicTacToeScene extends Phaser.Scene {
  private context!: Context;
  private ratio = 1;
  private grid = new GridBoard(fitGrid({ x: 0, y: 0, width: 1, height: 1 }, 3, 3), 3, 3);
  private dock = { x: 0, y: 0, width: 1, height: 1 };
  private lines!: Phaser.GameObjects.Graphics;
  private highlights!: Phaser.GameObjects.Graphics;
  private marks!: Phaser.GameObjects.Graphics;
  private winLine!: Phaser.GameObjects.Graphics;
  private dockFrame!: Phaser.GameObjects.Graphics;
  private nextMark!: Phaser.GameObjects.Graphics;
  private ghost!: Phaser.GameObjects.Graphics;
  private dockLabel!: Phaser.GameObjects.Text;
  private readonly lock = new InputLock();
  /** A square tapped or dropped on but not yet confirmed by the server, drawn faintly. */
  private pending: number | null = null;
  private hover: number | null = null;
  private selected: Mark | null = null;
  private drag: Drag | null = null;
  /** How far the newest mark and the winning line have been drawn, 0-1, for their entrance animations. */
  private reveal = { cell: -1, mark: 1, line: 1 };
  private previousTurn: number | null = null;
  private boardRevision = -1;
  private controlling: boolean | undefined;
  private pointerId: number | null = null;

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
    this.dockFrame = this.add.graphics();
    this.nextMark = this.add.graphics();
    this.ghost = this.add.graphics().setDepth(5);
    this.dockLabel = this.add.text(0, 0, "").setOrigin(0, 0.5).setDepth(2);
    const view = this.view;
    this.previousTurn = view ? ticTacToeTurn(view) : null;
    this.boardRevision = this.context.detail().stateRevision;
    this.controlling = this.context.detail().you.controlling;
    this.layout(this.scale.width, this.scale.height);
    this.input.on("pointerdown", (pointer: Phaser.Input.Pointer) => this.pointerDown(pointer));
    this.input.on("pointermove", (pointer: Phaser.Input.Pointer) => this.pointerMove(pointer));
    this.input.on("pointerup", (pointer: Phaser.Input.Pointer) => this.pointerUp(pointer));
    this.input.on("pointerupoutside", (pointer: Phaser.Input.Pointer) => this.cancelDrag(pointer));
    this.input.on("pointercancel", (pointer: Phaser.Input.Pointer) => this.cancelDrag(pointer));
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
    // The dock is a real draggable next piece, not just an instruction to tap the grid.
    const dockSpace = Math.min(80 * this.ratio, height * 0.18);
    this.grid.layout = fitGrid({ x: 0, y: 0, width, height: height - dockSpace }, 3, 3, 12 * this.ratio);
    const { x, y, width: boardWidth } = this.grid.layout;
    const top = y + boardWidth + 10 * this.ratio;
    const dockHeight = Math.max(36 * this.ratio, height - top - 8 * this.ratio);
    this.dock = { x, y: top, width: boardWidth, height: dockHeight };
    this.render();
  }

  private cellAt(pointer: Phaser.Input.Pointer) {
    const cell = this.grid.cellAt(pointer.x, pointer.y);
    return cell ? cell.row * 3 + cell.column : null;
  }

  private emptyAt(pointer: Phaser.Input.Pointer) {
    const cell = this.cellAt(pointer);
    return cell !== null && this.view?.board[cell] === null ? cell : null;
  }

  private onDock(pointer: Phaser.Input.Pointer) {
    const { x, y, width, height } = this.dock;
    const margin = 8 * this.ratio;
    return pointer.x >= x - margin && pointer.x <= x + width + margin && pointer.y >= y - margin && pointer.y <= y + height + margin;
  }

  private startDrag(mark: Mark, origin: Drag["origin"], pointer: Phaser.Input.Pointer) {
    this.context.sound("select");
    this.pointerId = pointer.id;
    this.drag = { pointerId: pointer.id, mark, origin, startX: pointer.x, startY: pointer.y, moved: false, x: pointer.x, y: pointer.y };
    this.render();
  }

  private pointerDown(pointer: Phaser.Input.Pointer) {
    const view = this.view;
    if (!view || this.lock.locked || !this.myTurn() || this.pointerId !== null || !pointer.primaryDown) return;
    const cell = this.emptyAt(pointer);
    if (cell !== null && this.selected !== null) {
      this.selected = null;
      this.place(cell);
      return;
    }
    if (cell !== null) {
      this.startDrag(view.turn, "board", pointer);
      return;
    }
    if (this.onDock(pointer)) {
      this.startDrag(view.turn, "dock", pointer);
      return;
    }
    this.selected = null;
    this.render();
  }

  private pointerMove(pointer: Phaser.Input.Pointer) {
    if (this.drag && this.drag.pointerId === pointer.id) {
      const drag = this.drag;
      drag.x = pointer.x;
      drag.y = pointer.y;
      if (Math.hypot(pointer.x - drag.startX, pointer.y - drag.startY) >= 6 * this.ratio) drag.moved = true;
      this.hover = this.emptyAt(pointer);
      this.render();
      return;
    }
    const next = this.myTurn() ? this.emptyAt(pointer) : null;
    if (next === this.hover) return;
    this.hover = next;
    this.render();
  }

  private pointerUp(pointer: Phaser.Input.Pointer) {
    const drag = this.drag;
    if (!drag || drag.pointerId !== pointer.id) return;
    this.drag = null;
    this.pointerId = null;
    if (pointer.wasCanceled) { this.render(); return; }
    const cell = this.emptyAt(pointer);
    if (cell !== null && (drag.moved || drag.origin === "board")) {
      this.selected = null;
      this.place(cell);
      return;
    }
    if (!drag.moved && drag.origin === "dock") {
      // A dock tap selects the piece; the next tap on an empty square places it.
      this.selected = drag.mark;
    } else {
      this.selected = null;
      if (drag.moved) this.context.sound("invalid");
    }
    this.render();
  }

  private place(cell: number) {
    if (this.lock.locked || !this.myTurn()) return;
    this.pending = cell;
    this.hover = null;
    this.render();
    const release = this.lock.hold();
    void this.context.submit({ type: "place", cell }).finally(() => {
      release();
      this.pending = null;
      this.render();
    });
  }

  private cancelDrag(pointer: Phaser.Input.Pointer) {
    if (this.pointerId !== pointer.id) return;
    this.drag = null;
    this.pointerId = null;
    this.render();
  }

  private receive({ detail, events, live }: ActivityUpdate<View>) {
    if (live && detail.stateRevision === this.boardRevision && detail.you.controlling === this.controlling && !events.length) return;
    this.boardRevision = detail.stateRevision;
    this.controlling = detail.you.controlling;
    this.drag = null;
    this.pointerId = null;
    this.selected = null;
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

  private animate(part: "mark" | "line", cell = -1) {
    if (this.theme.reducedMotion) return;
    if (part === "mark") this.reveal.cell = cell;
    this.reveal[part] = 0;
    this.tweens.add({ targets: this.reveal, [part]: 1, duration: part === "mark" ? 180 : 320, ease: "Cubic.easeOut",
      onUpdate: () => this.render(), onComplete: () => this.render() });
  }

  private center(index: number) {
    return this.grid.center(index % 3, Math.floor(index / 3));
  }

  private dockCenter() {
    return { x: this.dock.x + this.dock.height / 2, y: this.dock.y + this.dock.height / 2 };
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
      const centre = this.center(index);
      this.drawSymbol(this.marks, mark, centre.x, centre.y, cell * 0.14, progress, 1);
    });
    if (this.pending !== null && view && view.board[this.pending] === null) {
      const centre = this.center(this.pending);
      this.drawSymbol(this.marks, view.turn, centre.x, centre.y, cell * 0.14, 1, 0.4);
    }

    this.winLine.clear();
    const line = view?.roundOver?.line;
    if (line) {
      const from = this.center(line[0]!);
      const to = this.center(line[2]!);
      const progress = this.reveal.line;
      this.winLine.lineStyle(Math.max(4, cell * 0.08), theme.success, 0.9)
        .lineBetween(from.x, from.y, from.x + (to.x - from.x) * progress, from.y + (to.y - from.y) * progress);
    }

    this.dockFrame.clear();
    if (view && !view.matchOver && !view.roundOver) {
      const centre = this.dockCenter();
      const enabled = this.myTurn();
      this.dockFrame.fillStyle(theme.surface, enabled ? 0.85 : 0.4)
        .fillRoundedRect(this.dock.x, this.dock.y, this.dock.width, this.dock.height, 8 * this.ratio)
        .lineStyle(Math.max(2, 2 * this.ratio), this.selected !== null ? theme.primary : theme.border, 1)
        .strokeRoundedRect(this.dock.x, this.dock.y, this.dock.width, this.dock.height, 8 * this.ratio);
      this.nextMark.clear();
      this.drawSymbol(this.nextMark, view.turn, centre.x, centre.y, this.dock.height * 0.12, 1, enabled ? 0.95 : 0.35);
      const labelX = centre.x + this.dock.height * 0.55;
      const wrapWidth = Math.max(40 * this.ratio, this.dock.x + this.dock.width - labelX - 8 * this.ratio);
      this.dockLabel.setPosition(labelX, centre.y)
        .setText(enabled ? `Drag ${view.turn === 0 ? "X" : "O"} or tap a square` : `${view.turn === 0 ? "X" : "O"} to play`)
        // Readable UI-sized text: grows a little with the dock but never drops below normal body size.
        .setFontFamily(theme.font).setFontSize(Phaser.Math.Clamp(this.dock.height * 0.16, 13 * this.ratio, 20 * this.ratio))
        .setWordWrapWidth(wrapWidth, true)
        .setColor(cssColor(theme.mutedText)).setAlpha(enabled ? 1 : 0.6);
    } else {
      this.nextMark.clear();
      this.dockLabel.setText("");
    }

    this.ghost.clear();
    if (this.drag) this.drawSymbol(this.ghost, this.drag.mark, this.drag.x, this.drag.y, cell * 0.14, 1, 0.8);
  }

  /** X is two strokes in the primary colour; O is a ring in the accent colour, so shape never depends on colour alone. */
  private drawSymbol(graphics: Phaser.GameObjects.Graphics, mark: Mark, x: number, y: number, size: number, progress: number, alpha: number) {
    const width = Math.max(4, size * 0.36);
    if (mark === 0) {
      graphics.lineStyle(width, this.theme.primary, alpha);
      const first = Math.min(1, progress * 2);
      const second = Math.max(0, progress * 2 - 1);
      graphics.lineBetween(x - size, y - size, x - size + 2 * size * first, y - size + 2 * size * first);
      if (second > 0) graphics.lineBetween(x + size, y - size, x + size - 2 * size * second, y - size + 2 * size * second);
    } else {
      graphics.lineStyle(width, this.theme.accent, alpha);
      graphics.beginPath();
      graphics.arc(x, y, size, -Math.PI / 2, -Math.PI / 2 + Math.PI * 2 * progress, false);
      graphics.strokePath();
    }
  }
}

export const Scene = TicTacToeScene;
