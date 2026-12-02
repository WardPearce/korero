import * as Phaser from "phaser";
import { soundBank } from "../../audio/shared-sounds";
import { bindScene, drawHighlights, fitGrid, glide, GridBoard, InputLock, outcomeSound, PieceInput, shake, turnArrived, type HighlightStyle,
  type SceneData } from "../../phaser/board";
import type { ActivityUpdate, SceneContext } from "../../phaser/bridge";
import { mix, cssColor } from "../../phaser/theme";
import { drawPiece, pieceKey } from "./pieces";
import { chessTurn, clockRemaining, colourOf, piecesFromFen, type ChessAction, type ChessView, type Colour, type PieceType } from "./status";

export const sounds = soundBank({
  move: (kit) => kit.wood("D4", 0.07, 0, 0.55),
  capture: (kit) => { kit.wood("G3", 0.08, 0, 0.75); kit.wood("D3", 0.1, 0.045, 0.5); },
  castle: (kit) => { kit.wood("D4", 0.06, 0, 0.5); kit.wood("A3", 0.07, 0.09, 0.5); },
  check: (kit) => { kit.bell("A5", 0.14, 0, 0.22); kit.tone("E5", 0.08, 0.02, 0.15); },
  promote: (kit) => { kit.tone("C5", 0.06, 0, 0.25); kit.tone("G5", 0.06, 0.06, 0.25); kit.bell("C6", 0.2, 0.12, 0.25); },
  offer: (kit) => kit.bell("F5", 0.2, 0, 0.2),
  lowTime: (kit) => { kit.tone("A5", 0.04, 0, 0.25); kit.tone("A5", 0.04, 0.12, 0.2); },
});

const files = "abcdefgh";
const squareName = (column: number, row: number) => `${files[column]}${8 - row}`;
const squareCell = (square: string) => ({ column: files.indexOf(square[0]!), row: 8 - Number(square[1]) });
/** Seconds left on the viewer's clock when a single warning sounds. */
const lowTimeMs = 10_000;

type Context = SceneContext<ChessView, ChessAction>;
type Sprite = Phaser.GameObjects.Image & { piece: string };

class ChessScene extends Phaser.Scene {
  private context!: Context;
  private ratio = 1;
  private grid = new GridBoard(fitGrid({ x: 0, y: 0, width: 1, height: 1 }, 8, 8), 8, 8);
  private squares!: Phaser.GameObjects.Graphics;
  private highlights!: Phaser.GameObjects.Graphics;
  private labels: Phaser.GameObjects.Text[] = [];
  /** Piece sprites by the square they stand on. */
  private sprites = new Map<string, Sprite>();
  private readonly lock = new InputLock();
  private pieceInput!: PieceInput<string>;
  private promotion: Phaser.GameObjects.Container | null = null;
  private previousTurn: number | null = null;
  private clockTimer: ReturnType<typeof setTimeout> | undefined;
  private warned = false;
  private textureSize = 0;
  private boardRevision = -1;
  private controlling: boolean | undefined;

  constructor() { super("board"); }

  init(data: SceneData<ChessView, ChessAction>) {
    this.context = data.context;
    this.ratio = data.pixelRatio;
  }

  private get view() { return this.context.detail().view; }

  private myColour(): Colour | null {
    const view = this.view;
    const seat = this.context.seat;
    return view && seat !== null ? colourOf(view, seat) : null;
  }

  private canMove() {
    const view = this.view;
    const detail = this.context.detail();
    return Boolean(view && detail.you.controlling && this.context.seat !== null && chessTurn(view) === this.context.seat && !this.promotion);
  }

  create() {
    this.squares = this.add.graphics();
    this.highlights = this.add.graphics();
    this.pieceInput = new PieceInput<string>(this, {
      lock: this.lock,
      dragThreshold: () => 6 * this.ratio,
      pieceAt: (x, y) => {
        if (!this.canMove()) return null;
        const square = this.squareAt(x, y);
        const sprite = square ? this.sprites.get(square) : undefined;
        if (!square || !sprite || !this.view?.legalMoves.some(({ from }) => from === square)) return null;
        return { key: square, object: sprite };
      },
      targetAt: (x, y) => this.squareAt(x, y),
      selectionChanged: (square) => {
        if (square) this.context.sound("select");
        this.drawHighlights();
      },
      drop: (from, target) => this.tryMove(from, target as string),
      restore: (square) => this.place(square, true),
    });
    this.previousTurn = this.view ? chessTurn(this.view) : null;
    this.boardRevision = this.context.detail().stateRevision;
    this.controlling = this.context.detail().you.controlling;
    this.layout(this.scale.width, this.scale.height);
    this.scheduleClockWarning();
    bindScene(this, this.context, {
      update: (update) => this.receive(update),
      theme: () => this.layout(this.scale.width, this.scale.height),
      resize: (width, height) => this.layout(width, height),
    });
    this.events.once("shutdown", () => clearTimeout(this.clockTimer));
  }

  private squareAt(x: number, y: number) {
    const cell = this.grid.cellAt(x, y);
    return cell ? squareName(cell.column, cell.row) : null;
  }

  private squareCenter(square: string) {
    const { column, row } = squareCell(square);
    return this.grid.center(column, row);
  }

  private layout(width: number, height: number) {
    this.ratio = (this.registry.get("pixelRatio") as number | undefined) ?? this.ratio;
    this.grid.layout = fitGrid({ x: 0, y: 0, width, height }, 8, 8, 8 * this.ratio);
    this.grid.flipped = this.myColour() === "b";
    this.ensureTextures();
    this.drawBoard();
    this.sync([], false);
  }

  /** Piece textures are drawn once at a size that stays sharp for the current board. */
  private ensureTextures() {
    const wanted = Math.min(256, Math.max(64, 2 ** Math.ceil(Math.log2(this.grid.layout.cell))));
    if (wanted <= this.textureSize) return;
    this.textureSize = wanted;
    for (const colour of ["w", "b"] as const) {
      for (const type of ["p", "n", "b", "r", "q", "k"] as const) {
        const key = pieceKey(type, colour);
        if (this.textures.exists(key)) this.textures.remove(key);
        this.textures.addCanvas(key, drawPiece(type, colour, wanted));
      }
    }
    for (const sprite of this.sprites.values()) sprite.setTexture(sprite.piece);
  }

  private drawBoard() {
    const theme = this.context.theme();
    const light = mix(theme.surface, 0xf2efe6, theme.dark ? 0.62 : 0.85);
    const dark = mix(theme.primary, theme.surface, theme.dark ? 0.55 : 0.35);
    const { cell } = this.grid.layout;
    this.squares.clear();
    for (let row = 0; row < 8; row++) {
      for (let column = 0; column < 8; column++) {
        const { x, y } = this.grid.origin(column, row);
        this.squares.fillStyle((row + column) % 2 ? dark : light, 1).fillRect(x, y, cell, cell);
      }
    }
    for (const label of this.labels) label.destroy();
    this.labels = [];
    const size = Math.max(9 * this.ratio, cell * 0.17);
    for (let index = 0; index < 8; index++) {
      // Files along the bottom edge and ranks along the left edge, from the viewer's side.
      const fileColumn = this.grid.flipped ? 7 - index : index;
      const bottomRow = this.grid.flipped ? 0 : 7;
      const file = this.grid.origin(fileColumn, bottomRow);
      this.labels.push(this.add.text(file.x + cell - size * 0.15, file.y + cell - size * 0.15, files[fileColumn]!, {
        fontFamily: theme.font, fontSize: `${size}px`, color: cssColor((fileColumn + bottomRow) % 2 ? light : dark) }).setOrigin(1, 1));
      const rankRow = this.grid.flipped ? 7 - index : index;
      const leftColumn = this.grid.flipped ? 7 : 0;
      const rank = this.grid.origin(leftColumn, rankRow);
      this.labels.push(this.add.text(rank.x + size * 0.2, rank.y + size * 0.1, String(8 - rankRow), {
        fontFamily: theme.font, fontSize: `${size}px`, color: cssColor((leftColumn + rankRow) % 2 ? light : dark) }));
    }
    for (const label of this.labels) label.setDepth(1);
  }

  /**
   * Makes the sprites match the authoritative board. Sprites that stayed put are reused, moved pieces glide from
   * their old squares, and anything left over (captures, optimistic moves the server rejected) is reconciled.
   */
  private sync(moves: { from: string; to: string }[], animate: boolean) {
    const view = this.view;
    const pieces = view ? piecesFromFen(view.fen) : new Map<string, { type: PieceType; colour: Colour }>();
    const old = this.sprites;
    const next = new Map<string, Sprite>();
    const cell = this.grid.layout.cell;
    const take = (square: string, key: string) => {
      const sprite = old.get(square);
      if (sprite && sprite.piece === key) {
        old.delete(square);
        return sprite;
      }
      return undefined;
    };
    for (const [square, { type, colour }] of pieces) {
      const key = pieceKey(type, colour);
      const arrived = moves.find(({ to }) => to === square);
      // A promoted pawn keeps its sprite and changes texture.
      let sprite = take(square, key) ?? (arrived ? old.get(arrived.from) : undefined);
      if (sprite && old.get(arrived?.from ?? "") === sprite) old.delete(arrived!.from);
      if (!sprite) {
        sprite = this.add.image(0, 0, key) as Sprite;
        const start = this.squareCenter(square);
        sprite.setPosition(start.x, start.y);
      }
      sprite.piece = key;
      sprite.setTexture(key).setDisplaySize(cell * 0.92, cell * 0.92).setDepth(2);
      next.set(square, sprite);
    }
    for (const sprite of old.values()) {
      if (animate && !this.context.theme().reducedMotion) {
        this.tweens.add({ targets: sprite, alpha: 0, scale: sprite.scale * 0.6, duration: 160, onComplete: () => sprite.destroy() });
      } else sprite.destroy();
    }
    this.sprites = next;
    for (const square of next.keys()) this.place(square, animate);
    this.drawHighlights();
  }

  private place(square: string, animate: boolean) {
    const sprite = this.sprites.get(square);
    if (!sprite) return;
    const { x, y } = this.squareCenter(square);
    sprite.setDepth(2);
    glide(this, sprite, x, y, { duration: animate ? 170 : 0, reducedMotion: this.context.theme().reducedMotion });
  }

  private drawHighlights() {
    const view = this.view;
    if (!view) return;
    const cells: { x: number; y: number; style: HighlightStyle }[] = [];
    const add = (square: string, style: HighlightStyle) => cells.push({ ...this.squareCenter(square), style });
    if (view.lastMove) { add(view.lastMove.from, "last"); add(view.lastMove.to, "last"); }
    if (view.check) add(view.check, "check");
    const selected = this.pieceInput?.selected;
    if (selected) {
      add(selected, "selected");
      const pieces = piecesFromFen(view.fen);
      for (const { from, to } of view.legalMoves) if (from === selected) add(to, pieces.has(to) ? "capture" : "target");
    }
    drawHighlights(this.highlights, cells, this.grid.layout.cell, this.context.theme(), this.ratio);
  }

  private tryMove(from: string, to: string) {
    const view = this.view;
    const legal = view?.legalMoves.filter((move) => move.from === from && move.to === to) ?? [];
    if (!legal.length) {
      const sprite = this.sprites.get(from);
      this.place(from, true);
      if (sprite && from !== to) {
        this.context.sound("invalid");
        shake(this, sprite, 6 * this.ratio, this.context.theme().reducedMotion);
      }
      return;
    }
    // Show the move straight away; the server's answer confirms or undoes it.
    const sprite = this.sprites.get(from);
    if (sprite) {
      const { x, y } = this.squareCenter(to);
      sprite.setDepth(3);
      glide(this, sprite, x, y, { duration: 90, reducedMotion: this.context.theme().reducedMotion });
    }
    if (legal.some(({ promotion }) => promotion)) {
      this.choosePromotion(from, to);
      return;
    }
    this.send({ type: "move", from, to });
  }

  private send(action: ChessAction) {
    const release = this.lock.hold();
    void this.context.submit(action).finally(release);
  }

  /** Four pieces over the promotion square; choosing one sends the move, tapping elsewhere cancels it. */
  private choosePromotion(from: string, to: string) {
    const colour = this.myColour() ?? "w";
    const { cell } = this.grid.layout;
    const target = this.squareCenter(to);
    const theme = this.context.theme();
    const towardsCentre = target.y < this.grid.layout.y + this.grid.layout.height / 2 ? 1 : -1;
    const container = this.add.container(0, 0).setDepth(10);
    const backdrop = this.add.rectangle(0, 0, this.scale.width, this.scale.height, 0x000000, 0.35).setOrigin(0).setInteractive();
    backdrop.on("pointerdown", (pointer: Phaser.Input.Pointer, x: number, y: number, event: Phaser.Types.Input.EventData) => {
      event.stopPropagation();
      this.closePromotion();
      this.sync([], true);
    });
    container.add(backdrop);
    (["q", "r", "b", "n"] as const).forEach((type, index) => {
      const y = target.y + towardsCentre * index * cell;
      const tile = this.add.rectangle(target.x, y, cell, cell, theme.surface, 1).setStrokeStyle(2 * this.ratio, theme.primary).setInteractive();
      const piece = this.add.image(target.x, y, pieceKey(type, colour)).setDisplaySize(cell * 0.85, cell * 0.85);
      tile.on("pointerdown", (_pointer: Phaser.Input.Pointer, _x: number, _y: number, event: Phaser.Types.Input.EventData) => {
        event.stopPropagation();
        this.closePromotion();
        this.send({ type: "move", from, to, promotion: type });
      });
      container.add([tile, piece]);
    });
    this.promotion = container;
  }

  private closePromotion() {
    this.promotion?.destroy();
    this.promotion = null;
  }

  private receive({ detail, events, live }: ActivityUpdate<ChessView>) {
    // A spectator joining or a seat reconnecting must not cancel a drag or promotion choice.
    if (live && detail.stateRevision === this.boardRevision && detail.you.controlling === this.controlling && !events.length) {
      this.scheduleClockWarning();
      return;
    }
    this.boardRevision = detail.stateRevision;
    this.controlling = detail.you.controlling;
    this.closePromotion();
    this.pieceInput.clear();
    const view = detail.view;
    const flipped = view ? this.myColour() === "b" : false;
    if (flipped !== this.grid.flipped) {
      this.layout(this.scale.width, this.scale.height);
    }
    if (this.promotion) {
      this.closePromotion();
      this.sync([], true);
    }
    const moves: { from: string; to: string }[] = [];
    if (live) {
      for (const event of events) {
        if (event.type === "move") {
          const { from, to } = event as unknown as { from: string; to: string };
          moves.push({ from, to });
          if (event.castle) {
            const rank = to[1]!;
            moves.push(to[0] === "g" ? { from: `h${rank}`, to: `f${rank}` } : { from: `a${rank}`, to: `d${rank}` });
          }
          this.context.sound(event.promotion ? "promote" : event.capture ? "capture" : event.castle ? "castle" : "move");
          if (event.check && !event.mate) this.context.sound("check");
          this.context.announce(String(event.san));
        } else if (event.type === "drawOffered" && event.color !== this.myColour()) this.context.sound("offer");
        else if (event.type === "started") this.context.sound("gameStart");
        else if (event.type === "finished") {
          const sound = outcomeSound(detail);
          if (sound) this.context.sound(sound);
        }
      }
    }
    const turn = view ? chessTurn(view) : null;
    if (live && !detail.result && turnArrived(this.previousTurn, turn, detail.you.seat)) this.context.sound("turn");
    this.previousTurn = turn;
    this.sync(moves, live);
    this.scheduleClockWarning();
  }

  /** One quiet warning when the viewer's own clock passes ten seconds, timed without keeping the board rendering. */
  private scheduleClockWarning() {
    clearTimeout(this.clockTimer);
    const view = this.view;
    const colour = this.myColour();
    if (!view?.clock || !colour || view.outcome || this.warned) return;
    const remaining = clockRemaining(view, colour, this.context.serverNow());
    // Only warn as the clock crosses the line, not when a reconnect finds it already below.
    if (remaining === null || remaining <= lowTimeMs || view.clock.running !== colour) return;
    const wait = Math.max(0, remaining - lowTimeMs);
    this.clockTimer = setTimeout(() => {
      const current = this.view;
      if (current?.clock?.running === colour && !current.outcome && !this.warned) {
        this.warned = true;
        this.context.sound("lowTime");
      }
    }, wait);
  }
}

export const Scene = ChessScene;
