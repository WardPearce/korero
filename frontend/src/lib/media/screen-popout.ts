import { t } from "#lib/i18n";
import { popupControl, watchPopupState } from "#lib/connection/platform";
import { NativeScreenPlayback } from "./native-screen";
import type { ScreenVideo } from "./screen-types";
export interface ScreenPlayback {
  muted: boolean;
  volume: number;
}

export interface GridPopoutTile extends ScreenPlayback {
  id: string;
  title: string;
  stream: ScreenVideo;
  viewerCount?: number;
  /** Whether the viewer can stop this stream from the pop-up (remote shares only). */
  stoppable?: boolean;
}

export interface GridPopoutHandle {
  close: () => void;
  focus: () => void;
  setTiles: (tiles: GridPopoutTile[]) => void;
}

const svgNamespace = "http://www.w3.org/2000/svg";

// Lucide glyphs, drawn inline since the pop-up has no Svelte runtime.
const icons = {
  minimize: [["path", { d: "M5 12h14" }]],
  maximize: [["rect", { width: "18", height: "18", x: "3", y: "3", rx: "2" }]],
  restore: [["rect", { width: "14", height: "14", x: "8", y: "8", rx: "2", ry: "2" }], ["path", { d: "M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2" }]],
  close: [["path", { d: "M18 6 6 18" }], ["path", { d: "m6 6 12 12" }]],
  fullscreen: [["path", { d: "M8 3H5a2 2 0 0 0-2 2v3" }], ["path", { d: "M21 8V5a2 2 0 0 0-2-2h-3" }],
    ["path", { d: "M3 16v3a2 2 0 0 0 2 2h3" }], ["path", { d: "M16 21h3a2 2 0 0 0 2-2v-3" }]],
  exitFullscreen: [["path", { d: "M8 3v3a2 2 0 0 1-2 2H3" }], ["path", { d: "M21 8h-3a2 2 0 0 1-2-2V3" }],
    ["path", { d: "M3 16h3a2 2 0 0 1 2 2v3" }], ["path", { d: "M16 21v-3a2 2 0 0 1 2-2h3" }]],
  returnToApp: [["rect", { width: "18", height: "18", x: "3", y: "3", rx: "2" }], ["path", { d: "M3 9h18" }]],
  viewers: [["path", { d: "M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2" }], ["circle", { cx: "9", cy: "7", r: "4" }],
    ["path", { d: "M22 21v-2a4 4 0 0 0-3-3.87" }], ["path", { d: "M16 3.13a4 4 0 0 1 0 7.75" }]],
} satisfies Record<string, [string, Record<string, string>][]>;
type IconName = keyof typeof icons;

function icon(doc: Document, name: IconName, size: number) {
  const svg = doc.createElementNS(svgNamespace, "svg");
  for (const [attribute, value] of Object.entries({
    width: String(size), height: String(size), viewBox: "0 0 24 24", fill: "none", stroke: "currentColor",
    "stroke-width": "2", "stroke-linecap": "round", "stroke-linejoin": "round", "aria-hidden": "true",
  })) svg.setAttribute(attribute, value);
  for (const [tag, attributes] of icons[name]) {
    const child = doc.createElementNS(svgNamespace, tag);
    for (const [attribute, value] of Object.entries(attributes)) child.setAttribute(attribute, value);
    svg.append(child);
  }
  return svg;
}

/** An icon-only button whose label doubles as its tooltip. */
function iconButton(doc: Document, label: string, name: IconName, onclick: () => void, size = 16) {
  const button = doc.createElement("button");
  button.type = "button";
  button.className = "icon";
  button.onclick = onclick;
  setIconButton(doc, button, label, name, size);
  return button;
}

function setIconButton(doc: Document, button: HTMLButtonElement, label: string, name: IconName, size = 16) {
  if (button.getAttribute("aria-label") === label) return;
  button.setAttribute("aria-label", label);
  button.title = label;
  button.replaceChildren(icon(doc, name, size));
}

function divider(doc: Document) {
  const element = doc.createElement("span");
  element.className = "divider";
  element.setAttribute("aria-hidden", "true");
  return element;
}

function liveDot(doc: Document) {
  const element = doc.createElement("span");
  element.className = "live-dot";
  element.setAttribute("role", "img");
  element.setAttribute("aria-label", t("screen.viewer.live"));
  return element;
}

function viewerCountBadge(doc: Document) {
  const element = doc.createElement("span");
  element.className = "viewer-count";
  element.setAttribute("role", "img");
  const count = doc.createElement("span");
  element.append(icon(doc, "viewers", 14), count);
  const update = (value?: number) => {
    element.hidden = value === undefined;
    if (value === undefined) return;
    const label = t("screen.viewer.viewerCount", { count: value });
    element.setAttribute("aria-label", label);
    element.title = label;
    count.textContent = String(value);
  };
  update();
  return { element, update };
}

/** Copies the app's theme onto the pop-up, so it follows theme changes while open. */
function syncPopupTheme(doc: Document) {
  const appRoot = document.documentElement;
  const sync = () => {
    const appStyle = getComputedStyle(appRoot);
    for (const property of ["color-scheme", "--background", "--foreground", "--card", "--border", "--input",
      "--control-hover", "--control-height", "--radius", "--type-small", "--type-caption", "--font-sans",
      "--focus-ring", "--muted-foreground", "--destructive", "--titlebar-height"]) {
      doc.documentElement.style.setProperty(property, appStyle.getPropertyValue(property));
    }
  };
  sync();
  const observer = new MutationObserver(sync);
  observer.observe(appRoot, { attributeFilter: ["style"] });
  return () => observer.disconnect();
}

// Mirrors the in-app share tile header: a live dot and title, a quiet viewer count, ghost icon
// buttons with tooltips, and "Stop watching" set apart by a divider.
const popupBaseStyle = `
  html { font: var(--type-small)/1.5 var(--font-sans); background: var(--background); color: var(--foreground); }
  body { margin: 0; height: 100dvh; display: grid; grid-template-rows: auto minmax(0, 1fr); }
  header { display: flex; align-items: center; gap: 2px; min-width: 0; }
  body > header { min-height: 44px; padding: 0 6px 0 14px; background: var(--card); border-bottom: 1px solid var(--border); }
  .title { display: flex; flex: 1; align-items: center; gap: 8px; min-width: 0; margin-right: 8px; }
  .title strong { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-weight: 650; }
  .live-dot { flex: none; width: .45rem; height: .45rem; border-radius: 50%; background: var(--destructive); }
  .viewer-count {
    display: inline-flex; flex: none; align-items: center; gap: 4px; margin-right: 6px;
    color: var(--muted-foreground); font-size: var(--type-caption); font-variant-numeric: tabular-nums;
  }
  .viewer-count[hidden] { display: none; }
  .actions { display: flex; flex: none; align-items: center; gap: 2px; }
  .divider { flex: none; width: 1px; height: 18px; margin: 0 6px; background: var(--border); }
  button {
    display: inline-flex; flex: none; align-items: center; justify-content: center; gap: 6px;
    height: 32px; padding: 0 10px; border: 0; border-radius: var(--radius);
    background: transparent; color: var(--muted-foreground); cursor: pointer; font: inherit; font-weight: 500;
  }
  button:hover { background: var(--control-hover); color: var(--foreground); }
  button:focus-visible { outline: var(--focus-ring); outline-offset: 1px; }
  button.icon { width: 32px; padding: 0; }
  button.stop:hover { background: color-mix(in oklab, var(--destructive) 14%, transparent); color: var(--destructive); }
  :is(video, canvas) { display: block; width: 100%; background: #000; object-fit: contain; }
`;

const popupTitleBarStyle = `
  body > header.title-bar { min-height: var(--titlebar-height, 38px); padding-right: 0; -webkit-app-region: drag; user-select: none; }
  .title-bar button { -webkit-app-region: no-drag; }
  .window-controls { display: flex; align-self: stretch; margin-left: 4px; -webkit-app-region: no-drag; }
  .window-controls button { width: 46px; height: auto; padding: 0; border-radius: 0; }
  .window-controls button.close:hover { background: #e81123; color: #ffffff; }
`;

// While the pop-up fills the display its header floats over the video and fades after a moment of
// stillness, like the in-app fullscreen viewer. A single tile of the grid can also go fullscreen.
const popupFullscreenStyle = `
  body.fullscreen { grid-template-rows: minmax(0, 1fr); }
  body.fullscreen > header {
    position: fixed; inset: 0 0 auto; z-index: 1; border-bottom-color: transparent;
    background: color-mix(in oklab, var(--card) 82%, transparent); backdrop-filter: blur(8px);
    transition: opacity 160ms ease-out; -webkit-app-region: no-drag;
  }
  body.fullscreen .window-controls, body.fullscreen .divider:has(+ .window-controls) { display: none; }
  body.fullscreen.chrome-hidden { cursor: none; }
  body.fullscreen.chrome-hidden > header:not(:has(:focus-visible)) { opacity: 0; pointer-events: none; }
  .tile:fullscreen { border: 0; border-radius: 0; }
  .tile:fullscreen :is(video, canvas) { flex: 1; min-height: 0; aspect-ratio: auto; }
`;

const CHROME_HIDE_DELAY = 2500;

/**
 * Adds a fullscreen toggle to a pop-up: a header button for the whole window, and double-clicking
 * a video fullscreens `target(video)` (the whole window by default). Returns a cleanup.
 */
function addPopupFullscreen(
  doc: Document,
  actions: HTMLElement,
  header: HTMLElement,
  target: (video: HTMLVideoElement | HTMLCanvasElement) => Element = () => doc.documentElement,
) {
  const root = doc.documentElement;
  const toggle = (element: Element) => {
    if (doc.fullscreenElement) void doc.exitFullscreen().catch(() => {});
    // Fullscreen can be refused (no user gesture, policy); the window keeps working as it was.
    else void element.requestFullscreen?.().catch(() => {});
  };
  const button = iconButton(doc, t("screenPopout.fullscreen"), "fullscreen", () => toggle(root));
  actions.prepend(button);
  const doubleClicked = (event: MouseEvent) => {
    // The video belongs to the pop-up's realm, so `instanceof HTMLVideoElement` would not match.
    const video = event.target as HTMLVideoElement | HTMLCanvasElement;
    if (video.localName === "video" || video.localName === "canvas") toggle(target(video));
  };
  doc.addEventListener("dblclick", doubleClicked);

  let hideTimer: number | undefined;
  const view = doc.defaultView!;
  const scheduleHide = () => {
    view.clearTimeout(hideTimer);
    hideTimer = view.setTimeout(() => {
      // Keep the header up while the pointer rests on it.
      if (header.matches(":hover")) scheduleHide();
      else doc.body.classList.add("chrome-hidden");
    }, CHROME_HIDE_DELAY);
  };
  const reveal = () => {
    if (!doc.body.classList.contains("fullscreen")) return;
    doc.body.classList.remove("chrome-hidden");
    scheduleHide();
  };
  const changed = () => {
    const whole = doc.fullscreenElement === root;
    if (doc.fullscreenElement) setIconButton(doc, button, t("screenPopout.exitFullscreen"), "exitFullscreen");
    else setIconButton(doc, button, t("screenPopout.fullscreen"), "fullscreen");
    doc.body.classList.toggle("fullscreen", whole);
    if (whole) reveal();
    else {
      view.clearTimeout(hideTimer);
      doc.body.classList.remove("chrome-hidden");
    }
  };
  doc.addEventListener("fullscreenchange", changed);
  doc.addEventListener("pointermove", reveal);
  doc.addEventListener("pointerdown", reveal);
  return () => {
    view.clearTimeout(hideTimer);
    doc.removeEventListener("dblclick", doubleClicked);
    doc.removeEventListener("fullscreenchange", changed);
    doc.removeEventListener("pointermove", reveal);
    doc.removeEventListener("pointerdown", reveal);
  };
}

/**
 * Turns a pop-up's header into the frameless window's title bar: the header becomes the drag
 * handle and gains minimize, maximize and close buttons. Returns a cleanup for the state watcher.
 */
function addPopupTitleBar(doc: Document, header: HTMLElement, name: string, close: () => void) {
  header.classList.add("title-bar");
  const controls = doc.createElement("div");
  controls.className = "window-controls";
  const minimize = iconButton(doc, t("window.minimize"), "minimize", () => popupControl(name, "minimize"));
  const maximize = iconButton(doc, t("window.maximize"), "maximize", () => popupControl(name, "maximize"), 13);
  const closeButton = iconButton(doc, t("window.close"), "close", close, 17);
  closeButton.classList.add("close");
  controls.append(minimize, maximize, closeButton);
  header.append(divider(doc), controls);
  return watchPopupState((state) => {
    if (state.name !== name) return;
    setIconButton(doc, maximize, t(state.maximized ? "window.restore" : "window.maximize"), state.maximized ? "restore" : "maximize", 13);
  });
}

// Opens the whole grid of screen shares in its own window. The app keeps the grid
// in sync by calling `setTiles` whenever a share appears, disappears, or its playback
// changes; `close` docks it back into the app. Mirrors `openScreenPopout`, but renders
// a responsive grid of tiles instead of a single video.
function createPlayback(doc: Document, stream: ScreenVideo, title: string, playback: ScreenPlayback) {
  if (stream instanceof NativeScreenPlayback) {
    const canvas = doc.createElement("canvas");
    canvas.setAttribute("aria-label", title);
    canvas.setAttribute("role", "img");
    const stop = stream.attach(canvas);
    const setPlayback = ({ muted, volume }: ScreenPlayback) => stream.setVolume?.(muted ? 0 : volume);
    setPlayback(playback);
    return { element: canvas, stop: () => stop?.(), setPlayback };
  }
  const video = doc.createElement("video");
  video.setAttribute("aria-label", title);
  video.autoplay = true;
  video.playsInline = true;
  video.defaultMuted = playback.muted;
  const setPlayback = ({ muted, volume }: ScreenPlayback) => {
    video.muted = muted;
    video.volume = volume;
  };
  setPlayback(playback);
  video.srcObject = stream;
  if (!playback.muted) {
    void video.play().catch(() => {
      video.muted = true;
      void video.play().catch(() => {});
    });
  }
  return { element: video, stop: () => { video.srcObject = null; }, setPlayback };
}

export function openGridPopout(
  title: string,
  onClose: () => void,
  onStopTile?: (id: string) => void,
  customTitleBar = false,
): GridPopoutHandle | undefined {
  const name = `korero-screen-grid-${crypto.randomUUID()}`;
  const popup = window.open("about:blank", name, "popup,width=1200,height=800");
  if (!popup || popup.closed) return undefined;

  try {
    const doc = popup.document;
    doc.title = title;
    doc.documentElement.lang = "en";
    const stopTheme = syncPopupTheme(doc);

    const style = doc.createElement("style");
    style.textContent = `
      ${popupBaseStyle}
      .grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 18rem), 1fr)); gap: 8px; padding: 8px 12px; overflow: auto; min-height: 0; align-content: start; }
      .tile { display: flex; flex-direction: column; min-width: 0; overflow: hidden; background: var(--card); border: 1px solid var(--border); border-radius: var(--radius); }
      .tile header { min-height: 39px; padding: 3px 4px 3px 10px; }
      .tile .title strong { font-weight: 600; }
      .tile button { height: 28px; padding: 0 8px; }
      .tile :is(video, canvas) { aspect-ratio: 16 / 9; }
      .empty { grid-column: 1 / -1; display: grid; place-items: center; min-height: 8rem; color: var(--muted-foreground); }
      ${popupFullscreenStyle}
      ${customTitleBar ? popupTitleBarStyle : ""}
    `;
    doc.head.append(style);

    const bar = doc.createElement("header");
    const heading = doc.createElement("div");
    heading.className = "title";
    const headingText = doc.createElement("strong");
    headingText.textContent = title;
    heading.append(headingText);
    const actions = doc.createElement("div");
    actions.className = "actions";
    const dock = iconButton(doc, t("screenPopout.returnToApp"), "returnToApp", () => close());
    actions.append(dock);
    bar.append(heading, actions);

    const grid = doc.createElement("div");
    grid.className = "grid";
    doc.body.replaceChildren(bar, grid);
    // Double-clicking a tile fills the display with just that share.
    const stopFullscreen = addPopupFullscreen(doc, actions, bar, (video) => video.closest(".tile") ?? video);

    interface TileEntry {
      card: HTMLElement;
      media: ReturnType<typeof createPlayback>;
      stream: ScreenVideo;
      name: HTMLElement;
      setViewerCount: (count?: number) => void;
    }
    const tiles = new Map<string, TileEntry>();

    const renderTile = (tile: GridPopoutTile): TileEntry => {
      const card = doc.createElement("article");
      card.className = "tile";
      const tileHeader = doc.createElement("header");
      const heading = doc.createElement("div");
      heading.className = "title";
      const name = doc.createElement("strong");
      name.textContent = tile.title;
      heading.append(liveDot(doc), name);
      const viewerCount = viewerCountBadge(doc);
      tileHeader.append(heading, viewerCount.element);
      if (tile.stoppable && onStopTile) {
        const stop = doc.createElement("button");
        stop.type = "button";
        stop.className = "stop";
        stop.textContent = t("screenPopout.stopWatching");
        stop.setAttribute("aria-label", t("screen.viewer.stopWatchingNamed", { name: tile.title }));
        stop.onclick = () => onStopTile(tile.id);
        tileHeader.append(stop);
      }
      const media = createPlayback(doc, tile.stream, tile.title, tile);
      card.append(tileHeader, media.element);
      return { card, media, stream: tile.stream, name, setViewerCount: viewerCount.update };
    };

    const setTiles = (next: GridPopoutTile[]) => {
      for (const [id, entry] of tiles) {
        if (!next.some((tile) => tile.id === id)) {
          entry.media.stop();
          entry.card.remove();
          tiles.delete(id);
        }
      }
      if (next.length) grid.querySelector(".empty")?.remove();
      let previous: HTMLElement | null = null;
      for (const tile of next) {
        let entry = tiles.get(tile.id);
        if (!entry) {
          entry = renderTile(tile);
          tiles.set(tile.id, entry);
        }
        if (entry.name.textContent !== tile.title) entry.name.textContent = tile.title;
        entry.setViewerCount(tile.viewerCount);
        if (entry.stream !== tile.stream) {
          entry.media.stop();
          const next = createPlayback(doc, tile.stream, tile.title, tile);
          entry.media.element.replaceWith(next.element);
          entry.stream = tile.stream;
          entry.media = next;
        }
        entry.media.setPlayback(tile);
        const nextSibling: Element | null = previous ? previous.nextElementSibling : grid.firstElementChild;
        if (entry.card !== nextSibling) {
          grid.insertBefore(entry.card, nextSibling);
        }
        previous = entry.card;
      }
      if (!next.length && !grid.querySelector(".empty")) {
        const empty = doc.createElement("p");
        empty.className = "empty";
        empty.textContent = t("screenPopout.empty");
        grid.append(empty);
      }
    };

    let finished = false;
    const finish = () => {
      if (finished) return;
      finished = true;
      stopTheme();
      stopFullscreen();
      stopTitleBar?.();
      window.clearInterval(checkClosed);
      window.removeEventListener("pagehide", close);
      popup.removeEventListener("pagehide", finish);
      for (const entry of tiles.values()) entry.media.stop();
      onClose();
    };
    const close = () => {
      finish();
      popup.close();
    };
    const checkClosed = window.setInterval(() => { if (popup.closed) finish(); }, 500);
    window.addEventListener("pagehide", close);
    popup.addEventListener("pagehide", finish);
    const stopTitleBar = customTitleBar ? addPopupTitleBar(doc, bar, name, close) : undefined;

    return { close, focus: () => popup.focus(), setTiles };
  } catch {
    popup.close();
  }
}

export function openScreenPopout(
  stream: ScreenVideo,
  title: string,
  playback: ScreenPlayback,
  onClose: () => void,
  onStop?: () => void,
  customTitleBar = false,
) {
  const name = `korero-screen-share-${crypto.randomUUID()}`;
  const popup = window.open("about:blank", name, "popup,width=960,height=600");
  if (!popup || popup.closed) return;

  try {
    const doc = popup.document;
    doc.title = title;
    doc.documentElement.lang = "en";
    const stopTheme = syncPopupTheme(doc);

    const style = doc.createElement("style");
    style.textContent = `
      ${popupBaseStyle}
      body { background: #000; }
      :is(video, canvas) { height: 100%; }
      ${popupFullscreenStyle}
      ${customTitleBar ? popupTitleBarStyle : ""}
    `;
    doc.head.append(style);

    const header = doc.createElement("header");
    const heading = doc.createElement("div");
    heading.className = "title";
    const headingText = doc.createElement("strong");
    headingText.textContent = title;
    heading.append(liveDot(doc), headingText);
    const viewerCount = viewerCountBadge(doc);
    const actions = doc.createElement("div");
    actions.className = "actions";
    const dock = iconButton(doc, t("screenPopout.returnToApp"), "returnToApp", () => close());
    actions.append(dock);
    header.append(heading, viewerCount.element, actions);

    const media = createPlayback(doc, stream, title, playback);
    doc.body.replaceChildren(header, media.element);
    const stopFullscreen = addPopupFullscreen(doc, actions, header);

    let finished = false;
    const finish = () => {
      if (finished) return;
      finished = true;
      stopTheme();
      stopFullscreen();
      stopTitleBar?.();
      window.clearInterval(checkClosed);
      window.removeEventListener("pagehide", close);
      popup.removeEventListener("pagehide", finish);
      media.stop();
      onClose();
    };
    const close = () => {
      finish();
      popup.close();
    };
    const checkClosed = window.setInterval(() => { if (popup.closed) finish(); }, 500);
    window.addEventListener("pagehide", close);
    popup.addEventListener("pagehide", finish);
    if (onStop) {
      const stop = doc.createElement("button");
      stop.type = "button";
      stop.className = "stop";
      stop.textContent = t("screenPopout.stopWatching");
      stop.onclick = () => {
        close();
        onStop();
      };
      actions.append(divider(doc), stop);
    }
    const stopTitleBar = customTitleBar ? addPopupTitleBar(doc, header, name, close) : undefined;
    return {
      close,
      focus: () => popup.focus(),
      setViewerCount: viewerCount.update,
      setPlayback: (next: ScreenPlayback) => {
        if (finished || popup.closed) return;
        media.setPlayback(next);
      },
    };
  } catch {
    popup.close();
  }
}
