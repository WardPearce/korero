import { t } from "#lib/i18n";
import { popupControl, watchPopupState } from "#lib/connection/platform";
export interface ScreenPlayback {
  muted: boolean;
  volume: number;
}

export interface GridPopoutTile extends ScreenPlayback {
  id: string;
  title: string;
  stream: MediaStream;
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

function viewerCountBadge(doc: Document) {
  const element = doc.createElement("span");
  element.className = "viewer-count";
  const update = (count?: number) => {
    const label = count === undefined ? "" : t("screen.viewer.viewerCount", { count });
    element.hidden = count === undefined;
    if (element.textContent !== label) element.textContent = label;
  };
  return { element, update };
}

// Lucide's minus, square, copy and x glyphs, drawn inline since the pop-up has no Svelte runtime.
const windowIcons = {
  minimize: [["path", { d: "M5 12h14" }]],
  maximize: [["rect", { width: "18", height: "18", x: "3", y: "3", rx: "2" }]],
  restore: [["rect", { width: "14", height: "14", x: "8", y: "8", rx: "2", ry: "2" }], ["path", { d: "M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2" }]],
  close: [["path", { d: "M18 6 6 18" }], ["path", { d: "m6 6 12 12" }]],
} satisfies Record<string, [string, Record<string, string>][]>;

function windowIcon(doc: Document, icon: keyof typeof windowIcons, size: number) {
  const svg = doc.createElementNS(svgNamespace, "svg");
  for (const [name, value] of Object.entries({
    width: String(size), height: String(size), viewBox: "0 0 24 24", fill: "none", stroke: "currentColor",
    "stroke-width": "2", "stroke-linecap": "round", "stroke-linejoin": "round", "aria-hidden": "true",
  })) svg.setAttribute(name, value);
  for (const [tag, attributes] of windowIcons[icon]) {
    const child = doc.createElementNS(svgNamespace, tag);
    for (const [name, value] of Object.entries(attributes)) child.setAttribute(name, value);
    svg.append(child);
  }
  return svg;
}

const popupTitleBarStyle = `
  .title-bar { min-height: var(--titlebar-height, 38px); padding-block: 0; padding-right: 0; -webkit-app-region: drag; user-select: none; }
  .title-bar button { -webkit-app-region: no-drag; }
  .window-controls { display: flex; align-self: stretch; -webkit-app-region: no-drag; }
  .window-controls button {
    display: inline-flex; align-items: center; justify-content: center; width: 46px; min-height: 0; padding: 0;
    border: none; border-radius: 0; background: transparent; color: var(--muted-foreground);
  }
  .window-controls button:hover { background: var(--control-hover); color: var(--foreground); }
  .window-controls button.close:hover { background: #e81123; color: #ffffff; }
`;

/**
 * Turns a pop-up's header into the frameless window's title bar: the header becomes the drag
 * handle and gains minimize, maximize and close buttons. Returns a cleanup for the state watcher.
 */
function addPopupTitleBar(doc: Document, header: HTMLElement, name: string, close: () => void) {
  header.classList.add("title-bar");
  const controls = doc.createElement("div");
  controls.className = "window-controls";
  const control = (label: string, icon: keyof typeof windowIcons, size: number, onclick: () => void) => {
    const button = doc.createElement("button");
    button.type = "button";
    button.setAttribute("aria-label", label);
    button.title = label;
    button.append(windowIcon(doc, icon, size));
    button.onclick = onclick;
    return button;
  };
  const minimize = control(t("window.minimize"), "minimize", 16, () => popupControl(name, "minimize"));
  const maximize = control(t("window.maximize"), "maximize", 13, () => popupControl(name, "maximize"));
  const closeButton = control(t("window.close"), "close", 17, close);
  closeButton.classList.add("close");
  controls.append(minimize, maximize, closeButton);
  header.append(controls);
  return watchPopupState((state) => {
    if (state.name !== name) return;
    const label = t(state.maximized ? "window.restore" : "window.maximize");
    maximize.setAttribute("aria-label", label);
    maximize.title = label;
    maximize.replaceChildren(windowIcon(doc, state.maximized ? "restore" : "maximize", 13));
  });
}

// Opens the whole grid of screen shares in its own window. The app keeps the grid
// in sync by calling `setTiles` whenever a share appears, disappears, or its playback
// changes; `close` docks it back into the app. Mirrors `openScreenPopout`, but renders
// a responsive grid of tiles instead of a single video.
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
    const appRoot = document.documentElement;
    const syncTheme = () => {
      const appStyle = getComputedStyle(appRoot);
      for (const property of ["color-scheme", "--background", "--foreground", "--card", "--input",
        "--control-hover", "--control-height", "--radius", "--type-small", "--type-caption", "--font-sans", "--focus-ring",
        "--muted-foreground", "--titlebar-height"]) {
        doc.documentElement.style.setProperty(property, appStyle.getPropertyValue(property));
      }
    };
    syncTheme();

    const style = doc.createElement("style");
    style.textContent = `
      html { font: var(--type-small)/1.5 var(--font-sans); background: var(--background); color: var(--foreground); }
      body { margin: 0; height: 100dvh; display: grid; grid-template-rows: auto minmax(0, 1fr); }
      .bar { display: flex; align-items: center; justify-content: space-between; gap: 12px; padding: 8px 12px; background: var(--card); }
      .bar strong { font-size: var(--type-small); font-weight: 650; }
      .actions { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 6px; }
      .grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 18rem), 1fr)); gap: 8px; padding: 8px 12px; overflow: auto; min-height: 0; align-content: start; }
      .tile { display: flex; flex-direction: column; min-width: 0; overflow: hidden; background: var(--card); border: 1px solid var(--input); border-radius: var(--radius); }
      .tile header { display: flex; align-items: center; justify-content: space-between; gap: 6px; padding: 4px 6px 4px 8px; }
      .tile header strong { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; font-weight: 600; }
      .tile video { display: block; width: 100%; aspect-ratio: 16 / 9; background: #000; object-fit: contain; }
      .viewer-count { color: var(--muted-foreground); white-space: nowrap; }
      button {
        min-height: var(--control-height);
        padding: 0 10px;
        border: 1px solid var(--input);
        border-radius: var(--radius);
        background: var(--background);
        color: inherit;
        cursor: pointer;
        font: inherit;
      }
      button:hover { background: var(--control-hover); }
      button:focus-visible { outline: var(--focus-ring); outline-offset: 2px; }
      button.small { min-height: 0; padding: 2px 6px; font-size: var(--type-caption); }
      .empty { grid-column: 1 / -1; display: grid; place-items: center; min-height: 8rem; opacity: .7; }
      ${customTitleBar ? popupTitleBarStyle : ""}
    `;
    doc.head.append(style);

    const bar = doc.createElement("header");
    bar.className = "bar";
    const heading = doc.createElement("strong");
    heading.textContent = title;
    const actions = doc.createElement("div");
    actions.className = "actions";
    const dock = doc.createElement("button");
    dock.type = "button";
    dock.textContent = t("screenPopout.returnToApp");
    actions.append(dock);
    bar.append(heading, actions);

    const grid = doc.createElement("div");
    grid.className = "grid";
    doc.body.replaceChildren(bar, grid);

    interface TileEntry {
      card: HTMLElement;
      video: HTMLVideoElement;
      name: HTMLElement;
      setViewerCount: (count?: number) => void;
    }
    const tiles = new Map<string, TileEntry>();

    const renderTile = (tile: GridPopoutTile): TileEntry => {
      const card = doc.createElement("article");
      card.className = "tile";
      const tileHeader = doc.createElement("header");
      const name = doc.createElement("strong");
      name.textContent = tile.title;
      const viewerCount = viewerCountBadge(doc);
      tileHeader.append(name, viewerCount.element);
      if (tile.stoppable && onStopTile) {
        const stop = doc.createElement("button");
        stop.type = "button";
        stop.className = "small";
        stop.textContent = t("screenPopout.stopWatching");
        stop.onclick = () => onStopTile(tile.id);
        tileHeader.append(stop);
      }
      const video = doc.createElement("video");
      video.setAttribute("aria-label", tile.title);
      video.autoplay = true;
      video.playsInline = true;
      card.append(tileHeader, video);
      return { card, video, name, setViewerCount: viewerCount.update };
    };

    const setTiles = (next: GridPopoutTile[]) => {
      for (const [id, entry] of tiles) {
        if (!next.some((tile) => tile.id === id)) {
          entry.video.srcObject = null;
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
        if (entry.video.srcObject !== tile.stream) entry.video.srcObject = tile.stream;
        entry.video.muted = tile.muted;
        entry.video.volume = tile.volume;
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

    const themeObserver = new MutationObserver(syncTheme);
    themeObserver.observe(appRoot, { attributeFilter: ["style"] });
    let finished = false;
    const finish = () => {
      if (finished) return;
      finished = true;
      themeObserver.disconnect();
      stopTitleBar?.();
      window.clearInterval(checkClosed);
      window.removeEventListener("pagehide", close);
      popup.removeEventListener("pagehide", finish);
      for (const entry of tiles.values()) entry.video.srcObject = null;
      onClose();
    };
    const close = () => {
      finish();
      popup.close();
    };
    const checkClosed = window.setInterval(() => { if (popup.closed) finish(); }, 500);
    window.addEventListener("pagehide", close);
    popup.addEventListener("pagehide", finish);
    dock.onclick = close;
    const stopTitleBar = customTitleBar ? addPopupTitleBar(doc, bar, name, close) : undefined;

    return { close, focus: () => popup.focus(), setTiles };
  } catch {
    popup.close();
  }
}

export function openScreenPopout(
  stream: MediaStream,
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
    const appRoot = document.documentElement;
    const syncTheme = () => {
      const appStyle = getComputedStyle(appRoot);
      for (const property of ["color-scheme", "--background", "--foreground", "--card", "--input",
        "--control-hover", "--control-height", "--radius", "--type-small", "--font-sans", "--focus-ring",
        "--muted-foreground", "--titlebar-height"]) {
        doc.documentElement.style.setProperty(property, appStyle.getPropertyValue(property));
      }
    };
    syncTheme();

    const style = doc.createElement("style");
    style.textContent = `
      html { font: var(--type-small)/1.5 var(--font-sans); background: var(--background); color: var(--foreground); }
      body { margin: 0; height: 100dvh; display: grid; grid-template-rows: auto minmax(0, 1fr); }
      header { display: flex; align-items: center; justify-content: space-between; gap: 12px; padding: 8px 12px; background: var(--card); }
      .actions { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 6px; }
      header strong { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
      .viewer-count { color: var(--muted-foreground); white-space: nowrap; }
      video { width: 100%; height: 100%; background: #000; object-fit: contain; }
      button {
        min-height: var(--control-height);
        padding: 0 10px;
        border: 1px solid var(--input);
        border-radius: var(--radius);
        background: var(--background);
        color: inherit;
        cursor: pointer;
        font: inherit;
      }
      button:hover { background: var(--control-hover); }
      button:focus-visible { outline: var(--focus-ring); outline-offset: 2px; }
      ${customTitleBar ? popupTitleBarStyle : ""}
    `;
    doc.head.append(style);

    const header = doc.createElement("header");
    const heading = doc.createElement("strong");
    heading.textContent = title;
    const viewerCount = viewerCountBadge(doc);
    const actions = doc.createElement("div");
    actions.className = "actions";
    const dock = doc.createElement("button");
    dock.type = "button";
    dock.textContent = t("screenPopout.returnToApp");
    actions.append(dock);
    header.append(heading, viewerCount.element, actions);

    const video = doc.createElement("video");
    video.setAttribute("aria-label", title);
    video.autoplay = true;
    video.playsInline = true;
    video.defaultMuted = playback.muted;
    video.muted = playback.muted;
    video.volume = playback.volume;
    video.srcObject = stream;
    doc.body.replaceChildren(header, video);
    if (!playback.muted) {
      void video.play().catch(() => {
        // Browsers can block audible autoplay; fall back to silent playback of the share.
        video.muted = true;
        void video.play().catch(() => {});
      });
    }

    const themeObserver = new MutationObserver(syncTheme);
    themeObserver.observe(appRoot, { attributeFilter: ["style"] });
    let finished = false;
    const finish = () => {
      if (finished) return;
      finished = true;
      themeObserver.disconnect();
      stopTitleBar?.();
      window.clearInterval(checkClosed);
      window.removeEventListener("pagehide", close);
      popup.removeEventListener("pagehide", finish);
      video.srcObject = null;
      onClose();
    };
    const close = () => {
      finish();
      popup.close();
    };
    const checkClosed = window.setInterval(() => { if (popup.closed) finish(); }, 500);
    window.addEventListener("pagehide", close);
    popup.addEventListener("pagehide", finish);
    dock.onclick = close;
    if (onStop) {
      const stop = doc.createElement("button");
      stop.type = "button";
      stop.textContent = t("screenPopout.stopWatching");
      stop.onclick = () => {
        close();
        onStop();
      };
      actions.append(stop);
    }
    const stopTitleBar = customTitleBar ? addPopupTitleBar(doc, header, name, close) : undefined;
    return {
      close,
      focus: () => popup.focus(),
      setViewerCount: viewerCount.update,
      setPlayback: (next: ScreenPlayback) => {
        if (finished || popup.closed) return;
        video.muted = next.muted;
        video.volume = next.volume;
      },
    };
  } catch {
    popup.close();
  }
}
