<script lang="ts">
  import { untrack } from "svelte";
  import { ArrowRight, ChevronDown, Circle, Copy, Download, Eraser, Focus, Hand, Highlighter, Layers, Lock,
    Minus, MousePointer2, Pencil, PenLine, Plus, Redo2, Settings2, Square, StickyNote, Trash2, Type, Undo2 } from "@lucide/svelte";
  import { activityActionId, drawingKinds, type BoardDelta, type BoardPage, type BoardView, type DrawingKind,
    type DrawingObject, type DrawingPresence, type DrawingShape, type DrawingStyle } from "korero-chat/source";
  import { _ } from "#lib/i18n";
  import Modal from "#lib/components/Modal.svelte";
  import Tooltip from "#lib/components/Tooltip.svelte";
  import { Button, buttonVariants } from "#lib/components/ui/button/index.js";
  import * as Popover from "#lib/components/ui/popover/index.js";
  import { downloadFile } from "#lib/download-file";
  import type { ActivityRendererProps } from "../catalog";
  import { appendPoint, bounds, contentBounds, cursorColor, fit, fitTextHeight, hit, isStroke, presenceInterval, presenceLifetime,
    previewPoints, resizeShape, world, zoomAt, type Point, type Rect, type Viewport } from "./geometry";
  import { paint, pngBoard, svgBoard } from "./render";
  import { DrawingReplica } from "./replica";

  let { detail, signals, act, read, signal }: ActivityRendererProps = $props();
  const settings = $derived(detail.view as BoardView);
  const administer = $derived(detail.permissions.administer === true);
  const editable = $derived(detail.you.controlling && (settings.mode === "everyone" || (settings.mode === "organiser" && administer)));
  const tools = { select: MousePointer2, pen: PenLine, pencil: Pencil, highlighter: Highlighter, eraser: Eraser, line: Minus,
    arrow: ArrowRight, rectangle: Square, ellipse: Circle, text: Type, sticky: StickyNote, pan: Hand };
  type Tool = keyof typeof tools;
  const toolGroups = [
    { label: "navigation", tools: ["select", "pan"] },
    { label: "freehand", tools: ["pen", "pencil", "highlighter", "eraser"] },
    { label: "shapes", tools: ["line", "arrow", "rectangle", "ellipse"] },
    { label: "annotations", tools: ["text", "sticky"] },
  ] as const;
  const shortcuts: Partial<Record<Tool, string>> = { select: "v", pan: "h", pen: "p", eraser: "e", rectangle: "r", text: "t" };
  const toolsByShortcut = new Map(Object.entries(shortcuts).map(([tool, key]) => [key, tool as Tool]));
  const geometryFields = ["x", "y", "w", "h"] as const;
  type Gesture =
    | { pointer: number; kind: "pan"; last: Point }
    | { pointer: number; kind: "erase"; removed: Map<string, DrawingObject> }
    | { pointer: number; kind: "draw"; start: Point; shape: DrawingShape }
    | { pointer: number; kind: "move" | "resize"; start: Point; original: DrawingObject; shape: DrawingObject };

  const replica = new DrawingReplica();
  let objects = $state.raw<ReadonlyMap<string, DrawingObject>>(new Map());
  const ordered = $derived([...objects.values()].sort((first, second) => first.layer - second.layer));
  const objectCount = $derived($_("activities.drawing.objects", { count: ordered.length }));
  let selection = $state("");
  const selected = $derived(objects.get(selection));
  let tool = $state<Tool>("pen");
  const drawingTool = $derived(drawingKinds.some((kind) => kind === tool));
  const shapeTool = $derived(tool === "rectangle" || tool === "ellipse");
  const textTool = $derived(tool === "text" || tool === "sticky");
  const textSelection = $derived(selected?.kind === "text" || selected?.kind === "sticky" ? selected : undefined);
  let color = $state("#242634");
  let width = $state(4);
  let opacity = $state(1);
  let fill = $state("#fff3a3");
  let noteColor = $state("#fff3a3");
  let filled = $state(false);
  let outline = $state(true);
  let textSize = $state(22);
  let text = $state("");
  let textAt = $state.raw<Point | null>(null);
  let textPointer: number | undefined;
  let textKind = $state<"text" | "sticky">("text");
  let textOpen = $state(false);
  let editingText = $state.raw<DrawingObject | null>(null);
  let showCursors = $state(true);
  let viewportOnly = $state(false);
  let settingsOpen = $state(false);
  let objectsOpen = $state(false);
  let clearRevision = $state<number | null>(null);
  let clearOpen = $state(false);
  let active = false;
  let recovering = false;
  let ready = $state(false);
  let error = $state("");
  let exporting = $state(false);
  let viewport = $state.raw<Viewport>({ x: 0, y: 0, scale: 1 });
  const zoom = $derived(`${Math.round(viewport.scale * 100)}%`);
  let element: HTMLCanvasElement | undefined;
  let canvasWidth = 1;
  let canvasHeight = 1;
  let density = 1;
  let frame = 0;
  let retry: ReturnType<typeof setTimeout> | undefined;
  let gesture: Gesture | undefined;
  let space = false;
  let lastSignal = -Infinity;
  let latestPointer: Point | undefined;
  let signalTimer: ReturnType<typeof setTimeout> | undefined;
  let queue = Promise.resolve();
  const pointers = new Map<number, Point>();
  const optimistic = new Map<string, { shape: DrawingShape | null; revision?: number }>();

  function updates() {
    return (detail.updates ?? detail.events).filter(({ type }) => type === "drawing.delta") as unknown as BoardDelta[];
  }

  function refresh() {
    if (!active) return;
    ready = replica.receive(settings.documentRevision, updates());
    objects = replica.objects;
    for (const [id, pending] of optimistic) {
      if (pending.revision !== undefined && pending.revision <= replica.revision) optimistic.delete(id);
    }
    invalidate();
    if (!ready && !recovering && !retry) void recover();
  }

  async function recover() {
    recovering = true;
    try {
      await replica.recover((offset, revision) => read<BoardPage>(offset, revision), () => active);
      if (replica.revision < settings.documentRevision && !replica.receive(settings.documentRevision, updates())) {
        retry = setTimeout(() => { retry = undefined; refresh(); }, 400);
      }
    } catch {
      if (active) retry = setTimeout(() => { retry = undefined; refresh(); }, 1500);
    } finally {
      recovering = false;
      refresh();
    }
  }

  function attach(canvas: HTMLCanvasElement) {
    element = canvas;
    active = true;
    try { showCursors = localStorage.getItem("korero-board-cursors") !== "false"; } catch { /* Local preference is optional. */ }
    const resize = new ResizeObserver(() => {
      canvasWidth = Math.max(1, canvas.clientWidth);
      canvasHeight = Math.max(1, canvas.clientHeight);
      density = Math.min(3, window.devicePixelRatio || 1);
      canvas.width = Math.round(canvasWidth * density);
      canvas.height = Math.round(canvasHeight * density);
      invalidate();
    });
    resize.observe(canvas);
    const expireCursors = setInterval(invalidate, 500);
    refresh();
    return () => {
      active = false;
      element = undefined;
      resize.disconnect();
      cancelAnimationFrame(frame);
      clearInterval(expireCursors);
      clearTimeout(retry);
      clearTimeout(signalTimer);
    };
  }

  function invalidate() {
    if (active && !frame) frame = requestAnimationFrame(draw);
  }

  $effect(() => { detail; untrack(refresh); });
  $effect(() => { viewport; signals; selection; showCursors; untrack(invalidate); });
  $effect(() => {
    if (!editable) untrack(() => { cancel(); if (tool !== "select" && tool !== "pan") tool = "select"; });
  });

  function draw() {
    frame = 0;
    const ctx = element?.getContext("2d");
    if (!ctx) return;
    const now = Date.now();
    const participants = new Map(detail.players.filter((player) => !player.away && !player.left).map((player) => [player.accountId, player]));
    const remote = signals.flatMap((entry) => {
      const user = participants.get(entry.accountId);
      if (!user || entry.activityId !== detail.id || now - entry.receivedAt >= presenceLifetime) return [];
      return [{ name: user.displayName, color: cursorColor(user.accountId), data: entry.data as DrawingPresence }];
    });
    const draft = gesture && "shape" in gesture ? gesture.shape : undefined;
    const shapes: DrawingShape[] = [];
    for (const object of ordered) {
      if (gesture?.kind === "erase" && gesture.removed.has(object.id)) continue;
      const pending = optimistic.get(object.id);
      const shape = object.id === draft?.id ? draft : pending ? pending.shape : object;
      if (shape) shapes.push(shape);
    }
    for (const [id, pending] of optimistic) if (!objects.has(id) && pending.shape) shapes.push(pending.shape);
    if (draft && !objects.has(draft.id)) shapes.push(draft);
    for (const { data } of remote) if (data.preview && !objects.has(data.preview.id)) shapes.push(data.preview);
    ctx.setTransform(density, 0, 0, density, 0, 0);
    paint(ctx, canvasWidth, canvasHeight, viewport, settings, shapes);

    function highlight(shape: DrawingShape, stroke: string, handles = false) {
      const box = bounds(shape);
      const x = box.x * viewport.scale + viewport.x;
      const y = box.y * viewport.scale + viewport.y;
      ctx!.strokeStyle = stroke;
      ctx!.lineWidth = 1.5;
      ctx!.strokeRect(x - 3, y - 3, box.w * viewport.scale + 6, box.h * viewport.scale + 6);
      if (handles) {
        ctx!.fillStyle = stroke;
        ctx!.fillRect(x + box.w * viewport.scale - 4, y + box.h * viewport.scale - 4, 12, 12);
      }
    }
    const local = draft?.id === selection ? draft : selected;
    if (local) highlight(local, "#2879e8", editable);
    if (showCursors) for (const { color, name, data } of remote) {
      const x = data.x * viewport.scale + viewport.x;
      const y = data.y * viewport.scale + viewport.y;
      const remoteSelection = data.selection && objects.get(data.selection);
      if (remoteSelection) highlight(remoteSelection, color);
      ctx.fillStyle = color;
      ctx.beginPath();
      ctx.moveTo(x, y);
      ctx.lineTo(x + 5, y + 15);
      ctx.lineTo(x + 12, y + 9);
      ctx.closePath();
      ctx.fill();
      ctx.font = "12px sans-serif";
      ctx.fillRect(x + 10, y + 12, Math.min(220, ctx.measureText(name).width + 10), 19);
      ctx.fillStyle = "#ffffff";
      ctx.fillText(name, x + 15, y + 26, 210);
    }
  }

  function position(event: PointerEvent | WheelEvent) {
    const box = element!.getBoundingClientRect();
    return { x: event.clientX - box.left, y: event.clientY - box.top };
  }

  function startShape(kind: DrawingKind, at: Point): DrawingShape {
    const style: DrawingStyle = { color, width: kind === "highlighter" ? Math.min(width * 3, 100) : kind === "pencil" ? Math.max(.5, width * .5) : width,
      opacity: kind === "highlighter" ? Math.max(.05, opacity * .35) : opacity,
      fill: kind === "sticky" ? noteColor : filled || (!outline && (kind === "rectangle" || kind === "ellipse")) ? fill : null, outline, textSize };
    return { id: activityActionId(), kind, x: Math.round(at.x), y: Math.round(at.y), w: 0, h: 0, style,
      points: isStroke(kind) ? [] : undefined };
  }

  function find(point: Point, excluded?: ReadonlyMap<string, DrawingObject>) {
    for (let i = ordered.length - 1; i >= 0; i--) {
      const object = ordered[i]!;
      if (!excluded?.has(object.id) && !optimistic.has(object.id) && hit(object, point, 5 / viewport.scale)) return object;
    }
  }

  function toolAt(point: Point, screen: Point, pointer: number) {
    if (tool === "select") {
      const selectedBox = selected ? bounds(selected) : null;
      const corner = selectedBox && { x: (selectedBox.x + selectedBox.w) * viewport.scale + viewport.x,
        y: (selectedBox.y + selectedBox.h) * viewport.scale + viewport.y };
      if (editable && selected && corner && Math.hypot(screen.x - corner.x, screen.y - corner.y) < 16) {
        gesture = { pointer, kind: "resize", start: point, original: selected, shape: selected };
        return;
      }
      const object = find(point);
      selection = object?.id ?? "";
      if (object && editable) gesture = { pointer, kind: "move", start: point, original: object, shape: object };
    } else if (editable && ready) {
      if (tool === "eraser") {
        const object = find(point);
        gesture = { pointer, kind: "erase", removed: object ? new Map([[object.id, object]]) : new Map() };
      } else if (tool === "text" || tool === "sticky") {
        textAt = point;
        textKind = tool;
        textPointer = pointer;
      } else if (tool !== "pan") {
        gesture = { pointer, kind: "draw", start: point, shape: startShape(tool, point) };
      }
    }
  }

  function down(event: PointerEvent) {
    if (event.button !== 0 && event.button !== 1) return;
    const screen = position(event);
    pointers.set(event.pointerId, screen);
    element!.setPointerCapture(event.pointerId);
    element!.focus({ preventScroll: true });
    if (pointers.size > 1) { gesture = undefined; textAt = null; invalidate(); return; }
    const point = world(viewport, screen);
    if (space || tool === "pan" || event.button === 1 || (!editable && tool !== "select")) {
      gesture = { pointer: event.pointerId, kind: "pan", last: screen };
    } else {
      toolAt(point, screen, event.pointerId);
      if (gesture?.kind === "draw" && gesture.shape.points) {
        appendPoint(gesture.shape.points, gesture.start, point, event.pointerType === "pen" ? event.pressure : .65, viewport.scale, settings.maxPoints);
      }
    }
    presence(point);
    invalidate();
  }

  function move(event: PointerEvent) {
    const screen = position(event);
    const previous = pointers.get(event.pointerId);
    if (previous) pointers.set(event.pointerId, screen);
    if (previous && pointers.size === 2) {
      const other = [...pointers].find(([id]) => id !== event.pointerId)![1];
      const mid = (point: Point) => ({ x: (point.x + other.x) / 2, y: (point.y + other.y) / 2 });
      const from = Math.hypot(previous.x - other.x, previous.y - other.y);
      const to = Math.hypot(screen.x - other.x, screen.y - other.y);
      viewport = zoomAt(viewport, mid(previous), Math.max(1, to) / Math.max(1, from), mid(screen));
      return;
    }
    const point = world(viewport, screen);
    if (gesture?.pointer === event.pointerId) {
      if (gesture.kind === "pan") {
        viewport = { ...viewport, x: viewport.x + screen.x - gesture.last.x, y: viewport.y + screen.y - gesture.last.y };
        gesture.last = screen;
      } else if (gesture.kind === "draw") {
        const { shape, start } = gesture;
        if (shape.points) {
          const coalesced = event.getCoalescedEvents?.();
          for (const sample of coalesced?.length ? coalesced : [event]) {
            appendPoint(shape.points, start, world(viewport, position(sample)), event.pointerType === "pen" ? sample.pressure : .65,
              viewport.scale, settings.maxPoints);
          }
          shape.w = Math.max(shape.w, 1, Math.abs(shape.points.at(-3) ?? 0));
          shape.h = Math.max(shape.h, 1, Math.abs(shape.points.at(-2) ?? 0));
        } else {
          shape.w = Math.round(point.x - start.x);
          shape.h = Math.round(point.y - start.y);
        }
      } else if (gesture.kind === "erase") {
        const object = find(point, gesture.removed);
        if (object && gesture.removed.size < 32) gesture.removed.set(object.id, object);
      } else {
        const { original, start, kind } = gesture;
        const dx = Math.round(point.x - start.x), dy = Math.round(point.y - start.y);
        const rect = kind === "move" ? { x: original.x + dx, y: original.y + dy, w: original.w, h: original.h }
          : { x: original.x, y: original.y, w: original.w + dx, h: original.h + dy };
        gesture.shape = resizeShape(original, rect);
      }
      invalidate();
    }
    presence(point);
  }

  function up(event: PointerEvent) {
    const point = world(viewport, position(event));
    pointers.delete(event.pointerId);
    const current = gesture?.pointer === event.pointerId ? gesture : undefined;
    if (current) gesture = undefined;
    if (editable && current) {
      if (current.kind === "draw") {
        const shape = current.shape;
        if (shape.points?.length || shape.w || shape.h) void create(shape);
      } else if (current.kind === "move" || current.kind === "resize") {
        const { shape, original } = current;
        if (shape !== original) editObject(original, "update", shape);
      } else if (current.kind === "erase") {
        for (const object of current.removed.values()) editObject(object, "delete");
      }
    }
    if (textAt && editable && textPointer === event.pointerId) { text = ""; textOpen = true; }
    presence(point);
    invalidate();
  }

  function cancel(pointer?: number) {
    if (pointer !== undefined) pointers.delete(pointer);
    else pointers.clear();
    if (pointer === undefined || textPointer === pointer) { textAt = null; textPointer = undefined; }
    if (pointer === undefined || gesture?.pointer === pointer) {
      gesture = undefined;
      invalidate();
    }
  }

  function presence(point: Point) {
    if (!detail.you.controlling) return;
    latestPointer = point;
    if (signalTimer) return;
    const flush = () => {
      signalTimer = undefined;
      if (!active || !latestPointer || !detail.you.controlling) return;
      const draft = gesture?.kind === "draw" && editable ? gesture.shape : undefined;
      const preview = draft ? { ...draft, points: draft.points?.length ? previewPoints(draft.points) : undefined } : undefined;
      const { x, y } = latestPointer;
      lastSignal = performance.now();
      void signal({ x: Math.round(x), y: Math.round(y), selection: selection || undefined, preview }).catch(() => {});
    };
    const delay = presenceInterval - (performance.now() - lastSignal);
    if (delay > 0) signalTimer = setTimeout(flush, delay);
    else flush();
  }

  function run(action: () => Promise<void>, optimisticId?: string) {
    queue = queue.then(async () => {
      if (!active) return;
      error = "";
      try { await action(); }
      catch {
        if (optimisticId) optimistic.delete(optimisticId);
        error = "actionError";
        refresh();
      }
    });
    return queue;
  }

  function accept(events: readonly unknown[] | undefined, id?: string) {
    const delta = events?.find((event) => (event as BoardDelta).type === "drawing.delta") as BoardDelta | undefined;
    if (!delta) return undefined;
    if (id) {
      const pending = optimistic.get(id);
      if (pending) pending.revision = delta.to;
    }
    replica.receive(delta.to, [delta]);
    refresh();
    return delta.to;
  }

  function create(shape: DrawingShape) {
    const points = shape.points;
    const size = Math.max(12, Math.min(512, Math.floor((settings.maxActionBytes - 600) / 21))) * 3;
    optimistic.set(shape.id, { shape });
    invalidate();
    return run(async () => {
      const first = await act({ type: "create", shape: { ...shape, points: points?.slice(0, size) } });
      let revision = accept(first.events, points && points.length > size ? undefined : shape.id);
      if (points) for (let offset = size; offset < points.length && active; offset += size) {
        if (revision === undefined) throw new Error("Missing drawing acknowledgement");
        const result = await act({ type: "append", id: shape.id, revision, w: shape.w, h: shape.h, points: points.slice(offset, offset + size) });
        revision = accept(result.events, offset + size >= points.length ? shape.id : undefined);
      }
      if (revision === undefined) optimistic.delete(shape.id);
      invalidate();
    }, shape.id);
  }

  function editObject(object: DrawingObject, type: "delete" | "update" | "editText" | "front" | "back", shape?: DrawingShape) {
    if (!editable || !ready || optimistic.has(object.id)) return;
    if (type === "delete" || shape) optimistic.set(object.id, { shape: shape ?? null });
    invalidate();
    void run(async () => {
      const result = await act({ type, id: object.id, revision: object.revision,
        x: shape?.x, y: shape?.y, w: shape?.w, h: shape?.h, text: type === "editText" ? shape?.text : undefined });
      if (accept(result.events, object.id) === undefined) optimistic.delete(object.id);
    }, object.id);
  }

  function history(type: "undo" | "redo") {
    if (editable && ready) void run(async () => { accept((await act({ type })).events); });
  }

  function center() { return { x: canvasWidth / 2, y: canvasHeight / 2 }; }
  function changeZoom(ratio: number) { viewport = zoomAt(viewport, center(), ratio); }
  function recenter() { viewport = fit(contentBounds(ordered), canvasWidth, canvasHeight); }

  function changeTool(next: Tool) {
    cancel();
    tool = next;
  }

  function keyboard(event: KeyboardEvent) {
    const target = event.target;
    if (textOpen || clearOpen || (target instanceof HTMLElement &&
      target.closest("input, textarea, select, button, [contenteditable], [role=dialog]"))) return;
    if (!element?.closest(".drawing-workspace")?.contains(document.activeElement)) return;
    const key = event.key.toLowerCase();
    const next = toolsByShortcut.get(key);
    if (key === "escape") { cancel(); selection = ""; }
    else if (key === " ") space = true;
    else if ((event.ctrlKey || event.metaKey) && key === "z") history(event.shiftKey ? "redo" : "undo");
    else if (event.ctrlKey || event.metaKey || event.altKey) return;
    else if (key === "enter" && selected && (selected.kind === "text" || selected.kind === "sticky")) editText(selected);
    else if (key === "delete" && selected) editObject(selected, "delete");
    else if (next && (editable || next === "select" || next === "pan")) changeTool(next);
    else if (key === "arrowleft") viewport = { ...viewport, x: viewport.x + 48 };
    else if (key === "arrowright") viewport = { ...viewport, x: viewport.x - 48 };
    else if (key === "arrowup") viewport = { ...viewport, y: viewport.y + 48 };
    else if (key === "arrowdown") viewport = { ...viewport, y: viewport.y - 48 };
    else if (key === "+" || key === "=") changeZoom(1.25);
    else if (key === "-") changeZoom(.8);
    else return;
    event.preventDefault();
  }

  function addAtCenter() {
    if (!editable || !ready || tool === "select" || tool === "pan" || tool === "eraser") return;
    const point = world(viewport, center());
    if (tool === "text" || tool === "sticky") {
      textKind = tool;
      textAt = point;
      text = "";
      textOpen = true;
    } else {
      const shape = startShape(tool, point);
      shape.w = 72;
      shape.h = 52;
      if (shape.points) shape.points = [0, 0, 65];
      void create(shape);
    }
  }

  function editText(object: DrawingObject) {
    if (!editable || !ready || (object.kind !== "text" && object.kind !== "sticky")) return;
    selection = object.id;
    editingText = object;
    textKind = object.kind;
    text = object.text ?? "";
    textOpen = true;
  }

  function closeText() {
    textOpen = false;
    textAt = null;
    textPointer = undefined;
    editingText = null;
  }

  function submitText(event: SubmitEvent) {
    event.preventDefault();
    if (!editable || !text.trim()) return;
    if (editingText) {
      const shape = { ...editingText, text };
      shape.h = fitTextHeight(shape);
      if (shape.text !== editingText.text) editObject(editingText, "editText", shape);
      closeText();
      return;
    }
    if (!textAt) return;
    const shape = startShape(textKind, textAt);
    shape.w = Math.max(140, textSize * 12);
    shape.h = textKind === "sticky" ? 120 : textSize * 2;
    shape.text = text;
    shape.h = fitTextHeight(shape);
    closeText();
    void create(shape);
  }

  function adjust(field: keyof Rect, value: number) {
    if (selected && Number.isFinite(value)) editObject(selected, "update", resizeShape(selected, { ...selected, [field]: value }));
  }

  function setting(values: Partial<BoardView>) {
    if (administer) void run(async () => { await act({ type: "settings",
      settings: { mode: settings.mode, background: settings.background, grid: settings.grid, ...values } }); });
  }

  async function exportBoard(format: "png" | "svg", entire: boolean) {
    if (exporting) return;
    exporting = true;
    try {
      const box = entire ? contentBounds(ordered)
        : { ...world(viewport, { x: 0, y: 0 }), w: canvasWidth / viewport.scale, h: canvasHeight / viewport.scale };
      const blob = format === "svg" ? new Blob([svgBoard(box, settings, ordered)], { type: "image/svg+xml" })
        : await pngBoard(box, settings, ordered);
      if (blob) await downloadFile(`${$_("activities.drawing.filename")}.${format}`, blob);
      else error = "exportError";
    } catch { error = "exportError"; }
    finally { exporting = false; }
  }

  function toggleCursors(visible: boolean) {
    showCursors = visible;
    try { localStorage.setItem("korero-board-cursors", String(visible)); } catch { /* The change still applies to this view. */ }
  }
</script>

<svelte:window onkeydown={keyboard} onkeyup={(event) => { if (event.key === " ") space = false; }} onblur={() => { space = false; cancel(); }} />

{#snippet control(Icon: typeof PenLine | undefined, label: string, onclick: () => void, options?: {
  active?: boolean; disabled?: boolean; shortcut?: string; text?: string;
})}
  <Tooltip text={label}>
    {#snippet child({ props })}
      <Button {...props} class="board-control" variant="ghost" size={options?.text ? "default" : "icon"}
        aria-label={label} aria-pressed={options?.active} aria-keyshortcuts={options?.shortcut}
        disabled={options?.disabled} {onclick}>
        {#if Icon}<Icon size={18} aria-hidden="true" />{:else}{options?.text}{/if}
      </Button>
    {/snippet}
  </Tooltip>
{/snippet}

{#snippet panelTrigger(Icon: typeof Layers, label: string)}
  <Popover.Trigger class={[buttonVariants({ variant: "ghost" }), "panel-trigger"]}>
    <Icon size={16} aria-hidden="true" />
    <span>{label}</span>
    <ChevronDown size={14} class="panel-chevron" aria-hidden="true" />
  </Popover.Trigger>
{/snippet}

<section class="drawing-workspace" aria-label={$_("activities.games.whiteboard.name")}>
  <div class="control-deck">
    <div class="toolbar" role="group" aria-label={$_("activities.drawing.tools")}>
      {#each (editable ? toolGroups : toolGroups.slice(0, 1)) as group (group.label)}
        <div class="control-group" role="group" aria-label={$_(`activities.drawing.groups.${group.label}`)}>
          {#each group.tools as name (name)}
            {@const shortcut = shortcuts[name]?.toUpperCase()}
            {@const label = $_(`activities.drawing.tool.${name}`)}
            {@render control(tools[name], shortcut ? `${label} (${shortcut})` : label, () => changeTool(name), {
              active: (editable ? tool : tool === "pan" ? "pan" : "select") === name, shortcut,
            })}
          {/each}
        </div>
      {/each}
      {#if editable}
        <div class="control-group history" role="group" aria-label={$_("activities.drawing.history")}>
          {@render control(Undo2, $_("activities.drawing.undo"), () => history("undo"), { disabled: !ready, shortcut: "Control+Z Meta+Z" })}
          {@render control(Redo2, $_("activities.drawing.redo"), () => history("redo"), { disabled: !ready, shortcut: "Control+Shift+Z Meta+Shift+Z" })}
        </div>
      {:else}
        <span class="view-only"><Lock size={14} aria-hidden="true" />{$_("activities.drawing.viewOnly")}</span>
      {/if}
    </div>

    {#if editable}
      {@const Icon = tools[tool]}
      <div class="tool-options" role="group" aria-label={$_("activities.drawing.style")}>
        <span class="current-tool"><Icon size={16} aria-hidden="true" />{$_(`activities.drawing.tool.${tool}`)}</span>
        {#if drawingTool}
          <label class="swatch-field">
            <input type="color" bind:value={color} />
            {$_(textTool ? "activities.drawing.textColor" : "activities.drawing.color")}
          </label>
          {#if !textTool || tool === "sticky"}
            <label class="range-field">
              <span>{$_("activities.drawing.width")}</span>
              <span class="field-value" aria-hidden="true">{$_("activities.drawing.pixels", { value: width })}</span>
              <input type="range" min={.5} max={40} step={.5} bind:value={width}
                aria-valuetext={$_("activities.drawing.pixels", { value: width })}
                disabled={(shapeTool || tool === "sticky") && !outline} />
            </label>
          {/if}
          <label class="range-field">
            <span>{$_("activities.drawing.opacity")}</span>
            <span class="field-value" aria-hidden="true">{Math.round(opacity * 100)}%</span>
            <input type="range" min={.05} max={1} step={.05} bind:value={opacity} aria-valuetext={`${Math.round(opacity * 100)}%`} />
          </label>
          {#if textTool}
            <label class="range-field">
              <span>{$_("activities.drawing.textSize")}</span>
              <span class="field-value" aria-hidden="true">{$_("activities.drawing.pixels", { value: textSize })}</span>
              <input type="range" min={8} max={96} bind:value={textSize} aria-valuetext={$_("activities.drawing.pixels", { value: textSize })} />
            </label>
          {/if}
          {#if shapeTool}
            <label class="check-field"><input type="checkbox" checked={filled || !outline} disabled={!outline}
              onchange={(event) => { filled = event.currentTarget.checked; }} />{$_("activities.drawing.useFill")}</label>
            {#if filled || !outline}
              <label class="swatch-field"><input type="color" bind:value={fill} />{$_("activities.drawing.fill")}</label>
            {/if}
          {:else if tool === "sticky"}
            <label class="swatch-field"><input type="color" bind:value={noteColor} />{$_("activities.drawing.noteColor")}</label>
          {/if}
          {#if shapeTool || tool === "sticky"}
            <label class="check-field"><input type="checkbox" bind:checked={outline} />{$_("activities.drawing.outline")}</label>
          {/if}
          <Button class="context-action" variant="outline" size="sm" disabled={!ready} onclick={addAtCenter}>
            <Plus size={16} aria-hidden="true" />{$_("activities.drawing.addCentered")}
          </Button>
        {:else if tool === "select" && textSelection}
          <Button class="context-action" variant="outline" size="sm" disabled={!ready} onclick={() => editText(textSelection)}>
            <Type size={16} aria-hidden="true" />{$_("activities.drawing.editText")}
          </Button>
        {:else}
          <span class="tool-hint">{$_(`activities.drawing.hint.${tool}`)}</span>
        {/if}
      </div>
    {/if}
  </div>

  {#if error}<p class="form-error" role="alert">{$_(`activities.drawing.${error}`)}</p>{/if}
  <div class="canvas-frame">
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <canvas aria-label={$_("activities.drawing.canvas")} tabindex="0" data-tool={tool} aria-busy={!ready}
      {@attach (canvas) => untrack(() => attach(canvas))}
      ondblclick={() => {
        if (tool === "select" && selected) editText(selected);
      }}
      onpointerdown={down} onpointermove={move} onpointerup={up} onpointercancel={(event) => cancel(event.pointerId)}
      onlostpointercapture={(event) => { if (pointers.has(event.pointerId)) cancel(event.pointerId); }}
      onwheel={(event) => { event.preventDefault(); viewport = zoomAt(viewport, position(event), Math.exp(-event.deltaY * .002)); }}></canvas>
    {#if !ready}<p class="canvas-status" role="status">{$_("activities.drawing.loading")}</p>{/if}
  </div>

  <div class="board-footer">
    <div class="view-tools" role="group" aria-label={$_("activities.drawing.view")}>
      <div class="control-group">
        {@render control(Minus, $_("activities.drawing.zoomOut"), () => changeZoom(.8))}
        {@render control(undefined, $_("activities.drawing.resetAtZoom", { zoom }), () => {
          viewport = { x: 0, y: 0, scale: 1 };
        }, { text: zoom })}
        {@render control(Plus, $_("activities.drawing.zoomIn"), () => changeZoom(1.25))}
        {@render control(Focus, $_("activities.drawing.fit"), recenter)}
        <output class="sr-only">{zoom}</output>
      </div>
      <label class="check-field"><input type="checkbox" checked={showCursors} onchange={(event) => toggleCursors(event.currentTarget.checked)} />
        {$_("activities.drawing.cursors")}
      </label>
    </div>

    <div class="board-panels">
      <Popover.Root bind:open={objectsOpen}>
        {@render panelTrigger(Layers, objectCount)}
        <Popover.Content side="top" align="start" sideOffset={8} aria-label={objectCount} class="board-popover">
          <div class="popover-fields">
            {#if ordered.length}
              <label class="stacked-field">{$_("activities.drawing.selection")}
                <select value={selected?.id ?? ""} onchange={(event) => { selection = event.currentTarget.value; }}>
                  <option value="">{$_("activities.drawing.noSelection")}</option>
                  {#each ordered as object, index (object.id)}
                    <option value={object.id}>{$_(`activities.drawing.tool.${object.kind}`)} {index + 1}{object.text ? ` · ${object.text.slice(0, 36)}` : ""}</option>
                  {/each}
                </select>
              </label>
            {:else}
              <p class="panel-note">{$_("activities.drawing.emptyBoard")}</p>
            {/if}
            {#if selected && editable}
              {@const object = selected}
              <div class="geometry-fields">
                {#each geometryFields as field (field)}
                  <label class="stacked-field">{$_(`activities.drawing.geometry.${field}`)}
                    <input type="number" value={object[field]} disabled={!ready}
                      onchange={(event) => adjust(field, event.currentTarget.valueAsNumber)} />
                  </label>
                {/each}
              </div>
              <div class="panel-actions">
                {#if textSelection}
                  <Button size="sm" variant="outline" disabled={!ready} onclick={() => {
                    objectsOpen = false;
                    editText(object);
                  }}><Type size={16} aria-hidden="true" />{$_("activities.drawing.editText")}</Button>
                {/if}
                <Button size="sm" variant="outline" disabled={!ready} onclick={() => void create({ ...object, id: activityActionId(),
                  x: object.x + 24, y: object.y + 24 })}><Copy size={16} aria-hidden="true" />{$_("activities.drawing.duplicate")}</Button>
                <Button size="sm" variant="destructive" disabled={!ready} onclick={() => editObject(object, "delete")}>
                  <Trash2 size={16} aria-hidden="true" />{$_("activities.drawing.delete")}</Button>
                <Button size="sm" variant="outline" disabled={!ready} onclick={() => editObject(object, "front")}>{$_("activities.drawing.front")}</Button>
                <Button size="sm" variant="outline" disabled={!ready} onclick={() => editObject(object, "back")}>{$_("activities.drawing.back")}</Button>
              </div>
            {/if}
          </div>
        </Popover.Content>
      </Popover.Root>

      <Popover.Root>
        {@render panelTrigger(Download, $_("activities.drawing.export"))}
        <Popover.Content side="top" align="end" sideOffset={8} aria-label={$_("activities.drawing.export")} class="board-popover">
          <div class="popover-fields">
            <label class="stacked-field">{$_("activities.drawing.exportArea")}
              <select bind:value={viewportOnly}>
                <option value={false}>{$_("activities.drawing.allContent")}</option>
                <option value={true}>{$_("activities.drawing.viewportOnly")}</option>
              </select>
            </label>
            <div class="panel-actions">
              <Button size="sm" variant="outline" disabled={exporting || !ready} onclick={() => void exportBoard("png", !viewportOnly)}>
                <Download size={16} aria-hidden="true" />PNG</Button>
              <Button size="sm" variant="outline" disabled={exporting || !ready} onclick={() => void exportBoard("svg", !viewportOnly)}>
                <Download size={16} aria-hidden="true" />SVG</Button>
            </div>
          </div>
        </Popover.Content>
      </Popover.Root>

      {#if administer}
        <Popover.Root bind:open={settingsOpen}>
          {@render panelTrigger(Settings2, $_("activities.drawing.settings"))}
          <Popover.Content side="top" align="end" sideOffset={8} aria-label={$_("activities.drawing.settings")} class="board-popover">
            <div class="popover-fields">
              <label class="stacked-field">{$_("activities.drawing.editMode")}
                <select value={settings.mode} onchange={(event) => setting({ mode: event.currentTarget.value as BoardView["mode"] })}>
                  {#each ["everyone", "organiser", "readonly"] as mode (mode)}
                    <option value={mode}>{$_(`activities.drawing.mode.${mode}`)}</option>
                  {/each}
                </select>
              </label>
              <label class="swatch-field"><input type="color" value={settings.background}
                onchange={(event) => setting({ background: event.currentTarget.value })} />{$_("activities.drawing.background")}</label>
              <label class="check-field"><input type="checkbox" checked={settings.grid}
                onchange={(event) => setting({ grid: event.currentTarget.checked })} />{$_("activities.drawing.grid")}</label>
              <div class="panel-actions destructive-actions">
                <Button variant="destructive" size="sm" disabled={!ready || !ordered.length} onclick={() => {
                  clearRevision = replica.revision;
                  settingsOpen = false;
                  clearOpen = true;
                }}><Trash2 size={16} aria-hidden="true" />{$_("activities.drawing.clear")}</Button>
              </div>
            </div>
          </Popover.Content>
        </Popover.Root>
      {/if}
    </div>
  </div>
</section>

<Modal bind:open={() => textOpen, (open) => { if (!open) closeText(); }}
  title={editingText ? $_("activities.drawing.editText") : $_(`activities.drawing.tool.${textKind}`)}>
  <form class="text-form" onsubmit={submitText}>
    <textarea aria-label={$_("activities.drawing.text")} rows={4} maxlength={120} bind:value={text} required></textarea>
    <Button type="submit" disabled={!text.trim() || !editable}>{$_(`activities.drawing.${editingText ? "saveText" : "insert"}`)}</Button>
  </form>
</Modal>

<Modal bind:open={clearOpen} title={$_("activities.drawing.clear")} description={$_("activities.drawing.clearDescription")}>
  <Button variant="destructive" onclick={() => {
    const revision = clearRevision;
    clearOpen = false;
    if (revision !== null) void run(async () => { accept((await act({ type: "clear", revision })).events); });
  }}>{$_("activities.drawing.clear")}</Button>
</Modal>

<style>
  .drawing-workspace {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: .5rem;
    min-height: 0;
    min-width: 0;
    container-type: inline-size;
  }
  .control-deck, .board-footer {
    background: var(--background);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
  }
  .toolbar, .tool-options, .board-footer, .view-tools, .board-panels, .panel-actions {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: .375rem;
  }
  .toolbar, .board-footer { padding: .375rem; }
  .control-group {
    display: flex;
    align-items: center;
    gap: .125rem;
    padding: .125rem;
    background: var(--muted);
    border-radius: var(--radius-md);
    max-width: 100%;
  }
  .control-group :global(.board-control) { min-width: 2.5rem; min-height: 2.5rem; }
  .control-group :global(.board-control[aria-pressed="true"]) {
    background: var(--control-selected);
    color: var(--primary);
  }
  .history, .view-only, .tool-options :global(.context-action), .board-panels { margin-inline-start: auto; }
  .tool-options {
    border-top: 1px solid var(--border);
    padding: .375rem .625rem;
    gap: .375rem .875rem;
    min-height: 3.25rem;
    font-size: .8125rem;
  }
  .current-tool, .view-only, .swatch-field, .check-field {
    display: inline-flex;
    align-items: center;
    gap: .4rem;
    min-height: 2rem;
  }
  .current-tool { font-weight: 650; }
  .view-only { padding: 0 .5rem; }
  .view-only, .tool-hint, .field-value, .panel-note { color: var(--muted-foreground); }
  .tool-options :global(.context-action) { min-height: 2rem; white-space: normal; }
  .range-field {
    display: grid;
    grid-template-columns: auto 1fr;
    align-items: center;
    gap: 0 .5rem;
    min-width: 7.25rem;
  }
  .field-value { text-align: end; font-variant-numeric: tabular-nums; }
  .range-field input { grid-column: 1 / -1; width: 100%; min-height: 1.25rem; }
  .range-field input:disabled { opacity: .5; }
  input[type="range"], input[type="checkbox"] { accent-color: var(--primary); }
  input[type="checkbox"] { width: 1rem; height: 1rem; }
  input[type="color"] {
    width: 1.875rem;
    height: 1.875rem;
    padding: .2rem;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--background);
    cursor: pointer;
  }
  input[type="color"]::-webkit-color-swatch-wrapper { padding: 0; }
  input[type="color"]::-webkit-color-swatch { border: 0; border-radius: 3px; }
  input[type="color"]::-moz-color-swatch { border: 0; border-radius: 3px; }
  .canvas-frame {
    position: relative;
    flex: 1;
    min-height: clamp(14rem, 40vh, 28rem);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    overflow: hidden;
  }
  canvas { position: absolute; inset: 0; width: 100%; height: 100%; touch-action: none; }
  canvas:focus-visible { outline: 2px solid var(--ring); outline-offset: -2px; }
  canvas:not([data-tool="select"]) { cursor: crosshair; }
  canvas[data-tool="text"], canvas[data-tool="sticky"] { cursor: text; }
  canvas[data-tool="pan"] { cursor: grab; }
  canvas[data-tool="pan"]:active { cursor: grabbing; }
  .canvas-status {
    position: absolute;
    top: .625rem;
    inset-inline-start: .625rem;
    padding: .375rem .625rem;
    background: var(--background);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    pointer-events: none;
  }
  .view-tools { gap: .625rem; font-size: .8125rem; }
  .view-tools :global(.board-control) { font-variant-numeric: tabular-nums; }
  .board-panels :global(.panel-trigger) { min-height: 2.5rem; }
  .board-panels :global(.panel-chevron) { color: var(--muted-foreground); }
  :global(.board-popover[data-slot="popover-content"]) {
    width: min(19rem, calc(100vw - 1.5rem));
    max-height: var(--bits-popover-content-available-height);
    overflow: auto;
    padding: .75rem;
  }
  .popover-fields, .stacked-field { display: grid; gap: .375rem; min-width: 0; }
  .popover-fields { gap: .625rem; }
  .geometry-fields { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: .5rem; }
  .destructive-actions { border-top: 1px solid var(--border); padding-top: .625rem; }
  select, input[type="number"], textarea {
    width: 100%;
    min-width: 0;
    min-height: 2rem;
    background: var(--background);
    color: var(--foreground);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    padding: .375rem .5rem;
  }
  .text-form { display: grid; gap: .65rem; }

  @container (max-width: 39rem) {
    .board-panels { margin-inline-start: 0; }
  }
  @container (max-width: 27rem) {
    .toolbar, .board-footer { gap: .25rem; }
    .toolbar .control-group :global(.board-control) { width: 2.25rem; min-width: 2.25rem; min-height: 2.75rem; }
    .history, .tool-options :global(.context-action) { margin-inline-start: 0; }
    .board-panels { gap: .125rem; }
    .board-panels :global(.panel-trigger) { padding-inline: .375rem; }
    .board-panels :global(.panel-chevron) { display: none; }
  }
</style>
