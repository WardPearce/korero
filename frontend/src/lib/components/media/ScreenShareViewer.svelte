<script lang="ts">
  import Tooltip from "#lib/components/Tooltip.svelte";
  import Avatar from "#lib/components/Avatar.svelte";
  import { _ } from "#lib/i18n";
  import { screenShareSettings } from "#lib/media/screen-share-settings.svelte";
  import { BitsConfig, Portal } from "bits-ui";
  import { Eye, EyeOff, ExternalLink, GripVertical, LayoutGrid, Maximize, Minimize, PanelTop, Pencil, Play, Square, Users, Volume2, VolumeX, X } from "@lucide/svelte";
  import { onDestroy, onMount, tick, untrack } from "svelte";
  import { SvelteMap, SvelteSet } from "svelte/reactivity";
  import { Button, buttonVariants } from "#lib/components/ui/button/index.js";
  import * as ContextMenu from "#lib/components/ui/context-menu/index.js";
  import * as DropdownMenu from "#lib/components/ui/dropdown-menu/index.js";
  import { Root as Slider } from "#lib/components/ui/slider/index.js";
  import { openGridPopout, openScreenPopout, type ScreenPlayback } from "#lib/media/screen-popout";
  import { defaultScreenPlayback, getScreenFullscreen, getScreenPlayback, saveScreenPlayback } from "#lib/preferences";
  import { desktopApp, framelessDesktopWindow } from "#lib/connection/platform";
  import { getWorkspace } from "#lib/workspace";

  interface Share {
    id: string;
    title: string;
    stream?: MediaStream;
    loading: boolean;
    disabled: boolean;
    viewerCount?: number;
    watch: () => Promise<void>;
    stop: () => Promise<void>;
  }

  interface OwnShare {
    id: string;
    title: string;
    stream: MediaStream;
    live: boolean;
    viewerCount?: number;
    viewers?: { accountId: string; name: string }[];
    status: string;
    error: boolean;
    edit: () => void;
    stop: () => Promise<void>;
    resume?: () => void;
    /** Live controls for the audio viewers hear; absent when the share sends none. */
    audio?: {
      muted: boolean;
      volume: number;
      toggleMute: () => void;
      setVolume: (volume: number, persist?: boolean) => void;
    };
  }

  interface Tile {
    id: string;
    title: string;
    live: boolean;
    viewerCount?: number;
    stream?: MediaStream;
    share?: Share;
    own?: OwnShare;
  }

  let { entries, own, visible, inlineTarget, expanded = false, error }: {
    entries: Share[];
    own: OwnShare[];
    visible: boolean;
    inlineTarget?: HTMLElement;
    expanded?: boolean;
    error: string;
  } = $props();

  let fullscreenGrid = $state(false);
  let windowFocused = $state(typeof document === "undefined" || document.hasFocus());
  let focusedShare = $state<string>();
  // The stream shown large inside the grid itself, with the rest in a strip beneath it.
  let spotlightShare = $state<string>();
  // Tiles the user hid from the grid. Hidden streams stay subscribed so showing them again is instant.
  const hiddenShares = new SvelteSet<string>();
  let fullscreenDialog = $state<HTMLDialogElement>();
  let inlineViewer = $state<HTMLElement>();
  let popoutError = $state("");
  let floatingDismissed = $state(false);
  let gridPopout = $state<ReturnType<typeof openGridPopout>>();
  let volumeSlider = $state<HTMLElement | null>(null);
  // Where the user dragged the floating PiP, as its top-left corner. Unset keeps the default
  // bottom-right corner.
  let floatingPosition = $state<{ x: number; y: number }>();
  let floatingDrag: { id: number; x: number; y: number; left: number; top: number } | undefined;
  const popouts = new SvelteMap<string, NonNullable<ReturnType<typeof openScreenPopout>> & { stream: MediaStream }>();
  const playback = new SvelteMap<string, ScreenPlayback>();
  const videos = new Map<string, HTMLVideoElement>();
  let defaultPlayback = $state<ScreenPlayback>({ ...defaultScreenPlayback });
  const workspace = getWorkspace();
  const popupBody = $derived(visible && inlineTarget && inlineTarget.ownerDocument !== document ? inlineTarget.ownerDocument.body : undefined);
  const menuTarget = $derived(fullscreenDialog ?? popupBody ?? "body");
  // Pop-ups match the main window: frameless with the app's own title bar unless the native one is chosen.
  const customTitleBar = $derived(desktopApp() && framelessDesktopWindow() && !workspace.appearance.nativeTitleBar);
  // Your own shares are only shown inline on the channel page. The floating
  // picture-in-picture on other pages shows other members' shares only.
  const tiles: Tile[] = $derived([
    ...(visible ? own.map((entry) => ({ id: entry.id, title: entry.title, live: entry.live, stream: entry.stream,
      viewerCount: entry.viewerCount, own: entry })) : []),
    ...entries.map((share) => ({ id: share.id, title: share.title, live: true, stream: share.stream,
      viewerCount: share.viewerCount, share })),
  ]);
  const shownTiles = $derived(tiles.filter(({ id }) => !hiddenShares.has(id)));
  const hiddenTiles = $derived(tiles.filter(({ id }) => hiddenShares.has(id)));
  const playing = $derived(shownTiles.filter(({ id, stream }) => stream && !popouts.has(id)));
  // When the whole grid is popped out to its own window, those streams render there
  // instead of inline (or in the floating picture-in-picture).
  const gridPoppedOut = $derived(Boolean(gridPopout));
  const inlinePlaying = $derived(gridPoppedOut ? [] : playing);
  // The floating in-app viewer omits streams that were popped out to their own window:
  // they live only there until they are returned to the app.
  const active = $derived(tiles.filter((tile) => (tile.stream || tile.share?.loading) && !popouts.has(tile.id) && !gridPoppedOut));
  // Shares the user dismissed from the floating PiP. They keep streaming in the background and
  // reappear when the viewer returns inline.
  const floatingTiles = $derived(floatingDismissed ? [] : active.filter(({ id }) => !hiddenShares.has(id)));
  const floatingHidden = $derived(floatingDismissed ? [] : active.filter(({ id }) => hiddenShares.has(id)));
  const gridTiles = $derived(visible ? shownTiles : floatingTiles);
  const gridHidden = $derived(visible ? hiddenTiles : floatingHidden);
  const hasGrid = $derived(gridTiles.length > 1);
  const spotlightTile = $derived(hasGrid ? gridTiles.find(({ id }) => id === spotlightShare) : undefined);
  const stripTiles = $derived(spotlightTile ? gridTiles.filter((tile) => tile !== spotlightTile) : []);
  const focusedTile = $derived(inlinePlaying.find(({ id }) => id === focusedShare));
  const stage = $derived(focusedTile ? [focusedTile] : inlinePlaying);
  // The grid pop-up shows every stream, including your own share, even on pages
  // where the inline or floating viewer hides it.
  const popoutTiles = $derived([
    ...own.map((entry) => ({ ...entry, stoppable: false })),
    ...entries.map((share) => ({ ...share, stoppable: true })),
  ].filter((tile) => tile.stream && !popouts.has(tile.id)));

  // Keep a fullscreen view in the window where it was opened.
  let previousPopupBody: HTMLElement | undefined;
  $effect.pre(() => {
    if (previousPopupBody === popupBody) return;
    previousPopupBody = popupBody;
    fullscreenGrid = false;
    focusedShare = undefined;
  });

  $effect(() => {
    const popup = popupBody?.ownerDocument;
    const popupWindow = popup?.defaultView;
    let timer: number | undefined;
    // Check after focus settles, including when focus moves into an iframe or the call window.
    const update = () => {
      window.clearTimeout(timer);
      timer = window.setTimeout(() => { windowFocused = document.hasFocus() || Boolean(popup?.hasFocus()); });
    };
    update();
    window.addEventListener("focus", update);
    window.addEventListener("blur", update);
    popupWindow?.addEventListener("focus", update);
    popupWindow?.addEventListener("blur", update);
    return () => {
      window.clearTimeout(timer);
      window.removeEventListener("focus", update);
      window.removeEventListener("blur", update);
      popupWindow?.removeEventListener("focus", update);
      popupWindow?.removeEventListener("blur", update);
    };
  });

  $effect(() => {
    for (const [id, popup] of popouts) {
      const tile = tiles.find((tile) => tile.id === id && tile.stream === popup.stream);
      if (tile) popup.setViewerCount(tile.viewerCount);
      else popup.close();
    }
    for (const id of playback.keys()) {
      if (!tiles.some((tile) => tile.id === id && tile.stream)) playback.delete(id);
    }
    if (focusedShare && !focusedTile) focusedShare = undefined;
    for (const id of hiddenShares) {
      if (!tiles.some((tile) => tile.id === id)) hiddenShares.delete(id);
    }
    if (fullscreenGrid && !playing.length) fullscreenGrid = false;
    if (spotlightShare && !tiles.some(({ id }) => id === spotlightShare && !hiddenShares.has(id))) spotlightShare = undefined;
    if (gridPopout && !popoutTiles.length) gridPopout.close();
  });

  // Keep the grid pop-up window in sync: streams appear and disappear there as they
  // start and stop, and mute/volume changes in the app follow.
  $effect(() => {
    const popup = gridPopout;
    if (!popup) return;
    popup.setTiles(popoutTiles.map(({ id, title, stream, stoppable, viewerCount }) =>
      ({ id, title, stream: stream!, stoppable, viewerCount, ...playbackFor(id) })));
  });

  // Dismissing the floating PiP only hides it; returning to the channel shows the stream again.
  $effect(() => {
    if (visible && floatingDismissed) floatingDismissed = false;
  });

  onMount(() => {
    let cancelled = false;
    void getScreenPlayback().then((saved) => {
      if (cancelled) return;
      defaultPlayback = saved;
      applyDefaultPlayback(saved);
    }).catch(() => {});
    return () => { cancelled = true; };
  });

  onDestroy(() => {
    for (const popup of popouts.values()) popup.close();
    gridPopout?.close();
  });

  function playbackFor(id: string): ScreenPlayback {
    return playback.get(id) ?? defaultPlayback;
  }

  function applyPlayback(id: string, settings: ScreenPlayback) {
    const video = videos.get(id);
    if (video) {
      video.muted = settings.muted;
      video.volume = settings.volume;
    }
    popouts.get(id)?.setPlayback(settings);
  }

  function applyDefaultPlayback(settings: ScreenPlayback) {
    for (const id of videos.keys()) {
      if (!playback.has(id)) applyPlayback(id, settings);
    }
    for (const id of popouts.keys()) {
      if (!playback.has(id)) applyPlayback(id, settings);
    }
  }

  function updatePlayback(id: string, patch: Partial<ScreenPlayback>, persist = true) {
    const next = { ...playbackFor(id), ...patch };
    playback.set(id, next);
    applyPlayback(id, next);
    if (persist) {
      defaultPlayback = next;
      applyDefaultPlayback(next);
      void saveScreenPlayback(next).catch(() => {});
    }
  }

  function toggleMute(id: string) {
    const { muted, volume } = playbackFor(id);
    updatePlayback(id, muted ? { muted: false, volume: volume || 1 } : { muted: true });
  }

  function changeVolume(id: string, percent: number, persist = true) {
    updatePlayback(id, { volume: percent / 100, muted: percent === 0 }, persist);
  }

  function attachStream(video: HTMLVideoElement, id: string, stream: MediaStream) {
    // Untracked: the attachment must re-run only when the stream changes. Tracking playback here
    // would detach and reattach the video (a visible blink) on every mute or volume change, which
    // applyPlayback already handles in place.
    const settings = untrack(() => playbackFor(id));
    video.muted = settings.muted;
    video.volume = settings.volume;
    video.srcObject = stream;
    videos.set(id, video);
    if (!settings.muted) {
      void video.play().catch(() => {
        // Browsers can block audible autoplay. Keep the share playing and reflect the muted state.
        video.muted = true;
        playback.set(id, { ...playbackFor(id), muted: true });
        void video.play().catch(() => {});
      });
    }
    return () => {
      video.srcObject = null;
      if (videos.get(id) === video) videos.delete(id);
    };
  }

  function popOut(tile: Tile) {
    if (!tile.stream || popouts.has(tile.id)) return;
    popoutError = "";
    const popup = openScreenPopout(tile.stream, tile.title, playbackFor(tile.id),
      () => popouts.delete(tile.id),
      tile.share?.stop, customTitleBar);
    if (popup) {
      popup.setViewerCount(tile.viewerCount);
      popouts.set(tile.id, { ...popup, stream: tile.stream });
    } else popoutError = $_("screen.viewer.popoutError");
  }

  function popOutGrid() {
    if (gridPopout || !popoutTiles.length) return;
    popoutError = "";
    const popup = openGridPopout($_("screen.viewer.title"), () => {
      gridPopout = undefined;
    }, (id) => {
      const share = entries.find(({ id: shareId }) => shareId === id);
      if (share) void share.stop();
    }, customTitleBar);
    if (popup) gridPopout = popup;
    else popoutError = $_("screen.viewer.popoutError");
    // The streams now live in their own window, so leave any in-app fullscreen view.
    fullscreenGrid = false;
    focusedShare = undefined;
  }

  const floatingMargin = 8;

  function placeFloating(x: number, y: number) {
    if (!inlineViewer) return;
    const { width, height } = inlineViewer.getBoundingClientRect();
    floatingPosition = {
      x: Math.round(Math.max(floatingMargin, Math.min(window.innerWidth - width - floatingMargin, x))),
      y: Math.round(Math.max(floatingMargin, Math.min(window.innerHeight - height - floatingMargin, y))),
    };
  }

  function startFloatingDrag(event: PointerEvent) {
    if (visible || event.button !== 0 || floatingDrag || !inlineViewer) return;
    // Buttons in the header keep working; only the bare header and the grip start a drag.
    const target = event.target as HTMLElement;
    if (target.closest("button:not([data-floating-grip])")) return;
    const { left, top } = inlineViewer.getBoundingClientRect();
    floatingDrag = { id: event.pointerId, x: event.clientX, y: event.clientY, left, top };
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    event.preventDefault();
  }

  function moveFloatingDrag(event: PointerEvent) {
    if (floatingDrag?.id !== event.pointerId) return;
    placeFloating(floatingDrag.left + event.clientX - floatingDrag.x, floatingDrag.top + event.clientY - floatingDrag.y);
  }

  function endFloatingDrag(event: PointerEvent) {
    if (floatingDrag?.id === event.pointerId) floatingDrag = undefined;
  }

  function floatingKey(event: KeyboardEvent) {
    if (!inlineViewer) return;
    const step = event.shiftKey ? 64 : 16;
    const moves: Record<string, [number, number]> = {
      ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, -step], ArrowDown: [0, step],
    };
    const delta = moves[event.key];
    if (!delta) return;
    event.preventDefault();
    const { left, top } = inlineViewer.getBoundingClientRect();
    placeFloating(left + delta[0], top + delta[1]);
  }

  // Keep a moved PiP on screen when the window shrinks or the PiP changes size.
  function keepFloatingOnScreen() {
    if (floatingPosition) placeFloating(floatingPosition.x, floatingPosition.y);
  }

  function watchFloatingSize(node: HTMLElement) {
    const observer = new ResizeObserver(keepFloatingOnScreen);
    observer.observe(node);
    return () => observer.disconnect();
  }

  function showFullscreen(dialog: HTMLDialogElement) {
    const doc = dialog.ownerDocument;
    fullscreenDialog = dialog;
    dialog.showModal();
    // The frameless (non-native) title bar's drag region sits over the top of the
    // viewport and can swallow clicks on the viewer's controls, so mark the document
    // while the fullscreen viewer is open and let the stylesheet drop the bar.
    doc.documentElement.classList.add("screen-share-fullscreen");
    let attached = true;
    // Browsers refuse fullscreen on a <dialog> itself, so the page root goes fullscreen and the
    // modal dialog, already covering the viewport from the top layer, then covers the display.
    const root = doc.documentElement;
    // Leaving true fullscreen some other way (Esc, the OS) also leaves the viewer's fullscreen.
    const left = () => {
      if (doc.fullscreenElement !== root) void exitFullscreen();
    };
    // By default the viewer fills the whole display; the setting can keep it inside the app window.
    void getScreenFullscreen().catch(() => "screen" as const).then(async (mode) => {
      if (!attached || mode !== "screen" || !root.requestFullscreen || doc.fullscreenElement) return;
      try {
        await root.requestFullscreen();
      } catch {
        // Fullscreen can be refused (no user gesture, embedded frame); the in-window view still works.
        return;
      }
      if (attached) doc.addEventListener("fullscreenchange", left);
      else if (doc.fullscreenElement === root) void doc.exitFullscreen().catch(() => {});
    });
    return () => {
      attached = false;
      doc.removeEventListener("fullscreenchange", left);
      if (doc.fullscreenElement === root) void doc.exitFullscreen().catch(() => {});
      doc.documentElement.classList.remove("screen-share-fullscreen");
      dialog.close();
      fullscreenDialog = undefined;
    };
  }

  // In single-stream fullscreen, mouse movement anywhere or a click on the video reveals
  // the controls. They fade again after a moment of stillness.
  const CHROME_HIDE_DELAY = 2500;
  let chromeShown = $state(true);
  let chromeHeight = $state(0);
  let chromeTimer: ReturnType<typeof setTimeout> | undefined;

  function scheduleChromeHide() {
    clearTimeout(chromeTimer);
    chromeTimer = setTimeout(() => {
      // Keep the controls up while the pointer rests on them.
      if (fullscreenDialog?.querySelector(".viewer-header:hover, .tile-header:hover")) scheduleChromeHide();
      else chromeShown = false;
    }, CHROME_HIDE_DELAY);
  }

  function revealChrome() {
    chromeShown = true;
    scheduleChromeHide();
  }

  function toggleChrome() {
    if (chromeShown) {
      clearTimeout(chromeTimer);
      chromeShown = false;
    } else {
      revealChrome();
    }
  }

  function autoHideChrome(dialog: HTMLDialogElement) {
    const moved = (event: PointerEvent) => {
      if (event.pointerType === "mouse") revealChrome();
    };
    dialog.addEventListener("pointermove", moved);
    revealChrome();
    return () => {
      dialog.removeEventListener("pointermove", moved);
      clearTimeout(chromeTimer);
      chromeShown = true;
    };
  }

  function openFullscreenGrid() {
    fullscreenGrid = true;
    focusedShare = undefined;
  }

  async function focusShare(id: string) {
    focusedShare = id;
    await tick();
    fullscreenDialog
      ?.querySelector<HTMLButtonElement>(fullscreenGrid ? "[data-back-to-grid]" : "[data-exit-fullscreen]")
      ?.focus();
  }

  async function backToGrid() {
    const trigger = focusedShare;
    focusedShare = undefined;
    await tick();
    restoreFocus(fullscreenDialog, trigger);
  }

  async function exitFullscreen() {
    const trigger = fullscreenGrid ? "true" : focusedShare;
    fullscreenGrid = false;
    focusedShare = undefined;
    await tick();
    restoreFocus(inlineViewer, trigger);
  }

  function toggleSpotlight(id: string) {
    spotlightShare = spotlightShare === id ? undefined : id;
  }

  function hideShare(id: string) {
    hiddenShares.add(id);
    if (spotlightShare === id) spotlightShare = undefined;
    if (focusedShare === id) focusedShare = undefined;
  }

  function showShare(id: string) {
    hiddenShares.delete(id);
  }

  function showAllShares() {
    hiddenShares.clear();
  }

  function restoreFocus(viewer: HTMLElement | undefined, trigger: string | undefined) {
    const buttons = viewer?.querySelectorAll<HTMLButtonElement>("button[data-fullscreen]");
    for (const button of buttons ?? []) {
      if (button.dataset.fullscreen === trigger) {
        button.focus();
        return;
      }
    }
  }
</script>

<!-- grid: a tile in the inline grid; spotlight/strip: the large tile and the thumbnails beside it;
     fullscreen: a tile in the fullscreen grid; focused: the one stream shown fullscreen. -->
{#snippet tileContent(tile: Tile, mode: "grid" | "spotlight" | "strip" | "fullscreen" | "focused")}
  {@const id = tile.id}
  {@const canFocus = mode !== "focused"}
  {@const compact = mode === "strip"}
  {@const stream = tile.stream}
  {@const viewers = tile.own?.viewers ?? []}
  {@const popup = popouts.get(id)}
  {@const volumeLabelId = `${id}-volume`}
  <ContextMenu.Root>
    <ContextMenu.Trigger class="block min-w-0">
      <article class="share-tile" aria-label={tile.title}>
        <header class="tile-header">
          {#if tile.live}<span class="live-dot" aria-label={$_("screen.viewer.live")} role="img"></span>{/if}
          <Tooltip text={tile.title} side="bottom">{#snippet child({ props })}
            <span {...props} class="tile-name truncate">{tile.title}</span>
          {/snippet}</Tooltip>
          {#if tile.live && tile.viewerCount !== undefined}
            {@const label = $_("screen.viewer.viewerCount", { count: tile.viewerCount })}
            <span class="viewer-count" role="img" aria-label={label} title={label}>
              <Users size={14} aria-hidden="true" /> {tile.viewerCount}
            </span>
          {/if}
          {#if canFocus && !compact}
            <Tooltip text={$_("screen.viewer.hide")} side="bottom">{#snippet child({ props })}
              <Button {...props} size="icon-sm" variant="ghost" aria-label={$_("screen.viewer.hideNamed", { name: tile.title })}
                onclick={() => hideShare(id)}>
                <EyeOff aria-hidden="true" />
              </Button>
            {/snippet}</Tooltip>
          {/if}
          {#if compact}
            <!-- Thumbnails keep only the title; the context menu still has every control. -->
          {:else if tile.stream && !popup}
            {#if canFocus}
              <Tooltip text={$_("screen.viewer.fullscreenInApp")} side="bottom">{#snippet child({ props })}
                <Button {...props} size="icon-sm" variant="ghost" data-fullscreen={tile.id}
                  aria-label={$_("screen.viewer.fullscreenNamed", { name: tile.title })} onclick={() => focusShare(id)}>
                  <Maximize aria-hidden="true" />
                </Button>
              {/snippet}</Tooltip>
            {/if}
            {#if !popupBody}
              <Tooltip text={$_("screen.viewer.separateWindow")} side="bottom">{#snippet child({ props })}
                <Button {...props} size="icon-sm" variant="ghost" aria-label={$_("screen.viewer.popOutNamed", { name: tile.title })}
                  onclick={() => popOut(tile)}>
                  <ExternalLink aria-hidden="true" />
                </Button>
              {/snippet}</Tooltip>
            {/if}
          {/if}
          {#if compact}
            <!-- See above. -->
          {:else if tile.own}
            {#if tile.own.audio}
              {@const audio = tile.own.audio}
              <Tooltip text={audio.muted ? $_("screen.viewer.unmuteShareAudio") : $_("screen.viewer.muteShareAudio")} side="bottom">{#snippet child({ props })}
                <Button {...props} size="icon-sm" variant="ghost" aria-pressed={audio.muted}
                  aria-label={audio.muted ? $_("screen.viewer.unmuteShareAudioNamed", { name: tile.title }) : $_("screen.viewer.muteShareAudioNamed", { name: tile.title })}
                  onclick={audio.toggleMute}>
                  {#if audio.muted}<VolumeX aria-hidden="true" />{:else}<Volume2 aria-hidden="true" />{/if}
                </Button>
              {/snippet}</Tooltip>
            {/if}
            {#if !popupBody}
              <Tooltip text={$_("screen.viewer.edit")} side="bottom">{#snippet child({ props })}
                <Button {...props} size="icon-sm" variant="ghost" aria-label={$_("admin.editNamed", { name: tile.title })} onclick={() => tile.own?.edit()}>
                  <Pencil aria-hidden="true" />
                </Button>
              {/snippet}</Tooltip>
            {/if}
            <Tooltip text={$_("screen.viewer.stopSharing")} side="bottom">{#snippet child({ props })}
              <Button {...props} size="icon-sm" variant="ghost" aria-label={$_("screen.viewer.stopSharingNamed", { name: tile.title })} onclick={() => tile.own?.stop()}>
                <Square aria-hidden="true" />
              </Button>
            {/snippet}</Tooltip>
          {:else if tile.share && (tile.stream || tile.share.loading)}
            <span class="header-divider" aria-hidden="true"></span>
            <Button size="sm" variant="ghost" class="stop-watching" aria-label={$_("screen.viewer.stopWatchingNamed", { name: tile.title })}
              onclick={tile.share.stop}>
              <X aria-hidden="true" /> {$_("screenPopout.stopWatching")}
            </Button>
          {/if}
        </header>

        {#if popup}
          <div class="tile-placeholder">
            <Button size="sm" variant="outline" onclick={popup.focus}>{$_("screen.viewer.showWindow")}</Button>
            <Button size="sm" variant="ghost" onclick={popup.close}><PanelTop aria-hidden="true" /> {$_("screenPopout.returnToApp")}</Button>
          </div>
        {:else if stream && tile.own && !windowFocused && screenShareSettings.value.hidePreviewInBackground}
          <div class="tile-video">
            <div class="preview-skeleton" role="status"><span>{$_("screen.viewer.backgroundPreview")}</span></div>
          </div>
        {:else if stream}
          <div class="tile-video">
            <video autoplay playsinline aria-label={tile.title}
              {@attach (node) => attachStream(node, id, stream)}></video>
            {#if mode === "fullscreen" || (mode === "grid" && !hasGrid)}
              <button type="button" class="focus-preview"
                aria-label={$_(mode === "fullscreen" ? "screen.viewer.focusNamed" : "screen.viewer.fullscreenNamed", { name: tile.title })}
                onclick={() => focusShare(id)}></button>
            {:else if mode === "grid" || mode === "strip"}
              <button type="button" class="focus-preview" data-spotlight={id} aria-label={$_("screen.viewer.spotlightNamed", { name: tile.title })}
                onclick={() => toggleSpotlight(id)}></button>
            {:else if mode === "spotlight"}
              <button type="button" class="focus-preview leave" data-spotlight={id} aria-label={$_("screen.viewer.backToGrid")}
                onclick={() => toggleSpotlight(id)}></button>
            {:else if mode === "focused"}
              <!-- Back to grid stays in the header, so the video itself toggles the controls. -->
              <button type="button" class="focus-preview reveal" aria-expanded={chromeShown}
                aria-label={chromeShown ? $_("screen.viewer.hideControls") : $_("screen.viewer.showControls")}
                onclick={toggleChrome}></button>
            {/if}
            {#if tile.live && viewers.length}
              {@const names = viewers.map(({ name }) => name).join(", ")}
              <div class="viewer-avatars" role="img" aria-label={names} title={names}>
                {#each viewers.slice(0, 4) as viewer (viewer.accountId)}
                  <Avatar small name={viewer.name} accountId={viewer.accountId} />
                {/each}
                {#if viewers.length > 4}<span class="viewer-overflow">+{viewers.length - 4}</span>{/if}
              </div>
            {/if}
          </div>
        {:else if tile.share?.loading}
          <div class="tile-placeholder" role="status">{$_("screen.viewer.opening")}</div>
        {:else if tile.share}
          <button type="button" class="join-share" disabled={tile.share.disabled}
            aria-label={$_("screen.viewer.joinFrom", { name: tile.title })} onclick={tile.share.watch}>
            <span class="join-share-icon"><Play size={18} aria-hidden="true" /></span>
            <span class="join-share-copy">
              <span class="join-share-title">{$_("screen.viewer.join")}</span>
              <span class="join-share-hint">{$_("screen.viewer.watchLive", { name: tile.title })}</span>
            </span>
          </button>
        {/if}
        {#if tile.own?.status}
          <div class="tile-status">
            <span class={tile.own.error ? "form-error" : undefined} role={tile.own.error ? "alert" : "status"}>{tile.own.status}</span>
            {#if tile.own.resume}<Button size="sm" variant="outline" onclick={tile.own.resume}>{$_("screen.viewer.resume")}</Button>{/if}
          </div>
        {/if}
      </article>
    </ContextMenu.Trigger>
    <ContextMenu.Content class="max-w-[calc(100vw-1rem)]" portalProps={{ to: menuTarget }}>
      {#if tile.own?.audio}
        {@const audio = tile.own.audio}
        <!-- Your own preview never plays locally, so these control what viewers hear instead. -->
        <ContextMenu.Item closeOnSelect={false} onSelect={audio.toggleMute}>
          {#if audio.muted}
            <Volume2 aria-hidden="true" /> {$_("screen.viewer.unmuteShareAudio")}
          {:else}
            <VolumeX aria-hidden="true" /> {$_("screen.viewer.muteShareAudio")}
          {/if}
        </ContextMenu.Item>
        <ContextMenu.Separator />
        <ContextMenu.Item closeOnSelect={false} aria-labelledby={volumeLabelId} class="min-w-44 flex-col items-stretch gap-0"
          onSelect={() => volumeSlider?.querySelector<HTMLElement>('[role="slider"]')?.focus()}>
          <div class="flex items-center gap-1.5">
            <Volume2 aria-hidden="true" />
            <span id={volumeLabelId}>{$_("screen.viewer.shareAudioVolume")}</span>
            <span class="ml-auto tabular-nums">{audio.muted ? 0 : audio.volume}%</span>
          </div>
          <Slider type="single" min={0} max={100} class="min-h-6" thumbLabelledBy={volumeLabelId}
            bind:ref={volumeSlider} value={audio.muted ? 0 : audio.volume}
            onValueChange={(level) => audio.setVolume(level, false)}
            onValueCommit={(level) => audio.setVolume(level)} />
        </ContextMenu.Item>
      {:else}
        <ContextMenu.Item closeOnSelect={false} onSelect={() => toggleMute(id)}>
          {#if playbackFor(id).muted}
            <Volume2 aria-hidden="true" /> {$_("screen.viewer.unmute")}
          {:else}
            <VolumeX aria-hidden="true" /> {$_("screen.viewer.mute")}
          {/if}
        </ContextMenu.Item>
        <ContextMenu.Separator />
        <ContextMenu.Item closeOnSelect={false} aria-labelledby={volumeLabelId} class="min-w-44 flex-col items-stretch gap-0"
          onSelect={() => volumeSlider?.querySelector<HTMLElement>('[role="slider"]')?.focus()}>
          <div class="flex items-center gap-1.5">
            <Volume2 aria-hidden="true" />
            <span id={volumeLabelId}>{$_("screen.viewer.volume")}</span>
            <span class="ml-auto tabular-nums">{Math.round(playbackFor(id).volume * 100)}%</span>
          </div>
          <Slider type="single" min={0} max={100} class="min-h-6" thumbLabelledBy={volumeLabelId}
            bind:ref={volumeSlider} value={Math.round(playbackFor(id).volume * 100)}
            onValueChange={(level) => changeVolume(id, level, false)}
            onValueCommit={(level) => changeVolume(id, level)} />
        </ContextMenu.Item>
      {/if}
      {#if canFocus}
        <ContextMenu.Separator />
        {#if mode !== "fullscreen" && hasGrid && stream && !popup}
          <ContextMenu.Item onSelect={() => toggleSpotlight(id)}>
            {#if mode === "spotlight"}
              <LayoutGrid aria-hidden="true" /> {$_("screen.viewer.backToGrid")}
            {:else}
              <Maximize aria-hidden="true" /> {$_("screen.viewer.spotlight")}
            {/if}
          </ContextMenu.Item>
        {/if}
        <ContextMenu.Item onSelect={() => hideShare(id)}>
          <EyeOff aria-hidden="true" /> {$_("screen.viewer.hide")}
        </ContextMenu.Item>
      {/if}
      {#if tile.share && (stream || tile.share.loading || popup)}
        <ContextMenu.Separator />
        <ContextMenu.Item onSelect={() => tile.share?.stop()}>
          <X aria-hidden="true" /> {$_("screenPopout.stopWatching")}
        </ContextMenu.Item>
      {/if}
    </ContextMenu.Content>
  </ContextMenu.Root>
{/snippet}

{#snippet hiddenMenu(hidden: Tile[])}
  {#if hidden.length}
    <DropdownMenu.Root>
      <DropdownMenu.Trigger class={buttonVariants({ size: "sm", variant: "outline" })}>
        <EyeOff aria-hidden="true" /> {$_("screen.viewer.hiddenCount", { count: hidden.length })}
      </DropdownMenu.Trigger>
      <DropdownMenu.Content align="end" class="w-auto min-w-48 max-w-[calc(100vw-1rem)]" portalProps={{ to: menuTarget }}>
        {#each hidden as tile (tile.id)}
          <DropdownMenu.Item onSelect={() => showShare(tile.id)}>
            <Eye aria-hidden="true" /> <span class="truncate">{$_("screen.viewer.showNamed", { name: tile.title })}</span>
          </DropdownMenu.Item>
        {/each}
        {#if hidden.length > 1}
          <DropdownMenu.Separator />
          <DropdownMenu.Item onSelect={showAllShares}>
            <Eye aria-hidden="true" /> {$_("screen.viewer.showAll")}
          </DropdownMenu.Item>
        {/if}
      </DropdownMenu.Content>
    </DropdownMenu.Root>
  {/if}
{/snippet}

{#snippet errors()}
  {#if error}<p class="form-error" role="alert">{error}</p>{/if}
  {#if popoutError}<p class="form-error" role="alert">{popoutError}</p>{/if}
{/snippet}

<BitsConfig defaultPortalTo={popupBody}>
{#if (fullscreenGrid || focusedTile) && stage.length}
  {@const fullscreenHidden = tiles.filter(({ id, stream }) => hiddenShares.has(id) && stream && !popouts.has(id))}
  <Portal to={popupBody} disabled={!popupBody}>
  <dialog class={["share-fullscreen", { focused: focusedTile, "chrome-hidden": focusedTile && !chromeShown }]}
    style:--chrome-height="{chromeHeight}px" aria-label={$_("screen.viewer.fullscreenLabel")}
    {@attach showFullscreen} {@attach focusedTile ? autoHideChrome : undefined}
    oncancel={(event) => { event.preventDefault(); void exitFullscreen(); }}>
    <header class="viewer-header" bind:offsetHeight={chromeHeight}>
      <h2 class="truncate">{focusedTile?.title ?? $_("screen.viewer.title")}</h2>
      {#if fullscreenGrid}
        {#if !focusedTile}{@render hiddenMenu(fullscreenHidden)}{/if}
        {#if focusedTile}
          <Button size="sm" variant="outline" data-back-to-grid onclick={backToGrid}>
            <LayoutGrid aria-hidden="true" /> {$_("screen.viewer.backToGrid")}
          </Button>
        {/if}
        {#if !popupBody}
          <Tooltip text={$_("screen.viewer.separateWindow")} side="bottom">{#snippet child({ props })}
            <Button {...props} size="sm" variant="outline" aria-label={$_("screen.viewer.popOutAll")} onclick={popOutGrid}>
              <ExternalLink aria-hidden="true" /> {$_("screen.viewer.popOut")}
            </Button>
          {/snippet}</Tooltip>
        {/if}
      {/if}
      <Button size="sm" variant="outline" data-exit-fullscreen onclick={exitFullscreen}>
        <Minimize aria-hidden="true" /> {$_("screen.viewer.exitFullscreen")}
      </Button>
      {#if !fullscreenGrid && playing.length > 1}
        <Button size="sm" variant="outline" onclick={openFullscreenGrid}>
          <Maximize aria-hidden="true" /> {$_("screen.viewer.fullscreenGrid")}
        </Button>
      {/if}
    </header>
    {@render errors()}
    <div class={["share-grid", { single: stage.length === 1 }]}>
      {#each stage as tile (tile.id)}
        {@render tileContent(tile, focusedTile ? "focused" : "fullscreen")}
      {/each}
    </div>
  </dialog>
  </Portal>
{:else if (visible && (tiles.length || error || popoutError)) || floatingTiles.length}
  <Portal to={visible && inlineTarget ? inlineTarget : "body"} disabled={visible && !inlineTarget}>
    <section class={["share-viewer", { expanded, floating: !visible, moved: !visible && floatingPosition }]} aria-label={$_("screen.viewer.sharing")}
      bind:this={inlineViewer}
      style:left={!visible && floatingPosition ? `${floatingPosition.x}px` : undefined}
      style:top={!visible && floatingPosition ? `${floatingPosition.y}px` : undefined}
      {@attach (node) => visible ? undefined : watchFloatingSize(node)}>
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <header class="viewer-header" onpointerdown={startFloatingDrag} onpointermove={moveFloatingDrag}
        onlostpointercapture={endFloatingDrag}>
        {#if !visible}
          <Tooltip text={$_("screen.viewer.moveHint")}>{#snippet child({ props })}
            <button {...props} type="button" class="floating-grip" data-floating-grip aria-label={$_("screen.viewer.move")}
              onkeydown={floatingKey}>
              <GripVertical size={16} aria-hidden="true" />
            </button>
          {/snippet}</Tooltip>
        {/if}
        <h2>{$_("screen.viewer.title")}</h2>
        {#if !gridPopout}{@render hiddenMenu(gridHidden)}{/if}
        {#if spotlightTile && !gridPopout}
          <Button size="sm" variant="outline" onclick={() => spotlightShare = undefined}>
            <LayoutGrid aria-hidden="true" /> {$_("screen.viewer.backToGrid")}
          </Button>
        {/if}
        {#if inlinePlaying.length > 1}
          <Button size="sm" variant="outline" data-fullscreen="true" onclick={openFullscreenGrid}>
            <Maximize aria-hidden="true" /> {$_("screen.viewer.fullscreenGrid")}
          </Button>
        {/if}
        {#if inlinePlaying.length && !gridPopout && !popupBody}
          <Tooltip text={$_("screen.viewer.separateWindow")}>{#snippet child({ props })}
            <Button {...props} size="sm" variant="outline" aria-label={$_("screen.viewer.popOutAll")} onclick={popOutGrid}>
              <ExternalLink aria-hidden="true" /> {$_("screen.viewer.popOut")}
            </Button>
          {/snippet}</Tooltip>
        {/if}
        {#if !visible}
          <Tooltip text={$_("window.close")}>{#snippet child({ props })}
            <Button {...props} size="icon-sm" variant="ghost" aria-label={$_("screen.viewer.close")}
              onclick={() => floatingDismissed = true}>
              <X aria-hidden="true" />
            </Button>
          {/snippet}</Tooltip>
        {/if}
      </header>
      {#if gridPopout}
        <div class="grid-popout-note">
          <span>{$_("screen.viewer.openElsewhere")}</span>
          <Button size="sm" variant="outline" onclick={() => gridPopout?.focus()}>{$_("screen.viewer.showWindow")}</Button>
          <Button size="sm" variant="ghost" onclick={() => gridPopout?.close()}><PanelTop aria-hidden="true" /> {$_("screenPopout.returnToApp")}</Button>
        </div>
      {:else if spotlightTile}
        <div class="share-spotlight">
          {@render tileContent(spotlightTile, "spotlight")}
          {#if stripTiles.length}
            <div class="share-strip" role="list" aria-label={$_("screen.viewer.otherShares")}>
              {#each stripTiles as tile (tile.id)}
                <div role="listitem">{@render tileContent(tile, "strip")}</div>
              {/each}
            </div>
          {/if}
        </div>
      {:else}
        <div class="share-grid">
          {#each gridTiles as tile (tile.id)}
            {@render tileContent(tile, "grid")}
          {/each}
        </div>
      {/if}
      {@render errors()}
    </section>
  </Portal>
{/if}
</BitsConfig>

<svelte:window onresize={keepFloatingOnScreen} />

<style>
  .share-viewer, .share-fullscreen {
    display: flex;
    min-width: 0;
    flex-direction: column;
    background: var(--background);
  }
  .share-viewer {
    max-height: 52dvh;
    border-bottom: 1px solid var(--border);
  }
  .share-viewer.expanded { flex: 1; min-height: 0; max-height: none; border-bottom: 0; }
  .expanded .share-grid { align-content: start; }
  .expanded .share-grid :is(video, .preview-skeleton) { max-height: 50dvh; }
  .floating {
    -webkit-app-region: no-drag;
    position: fixed;
    z-index: 40;
    right: 12px;
    bottom: max(12px, var(--safe-area-inset-bottom));
    width: min(36rem, calc(100% - 24px));
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-floating);
  }
  .floating.moved { right: auto; bottom: auto; }
  .floating .viewer-header { cursor: grab; touch-action: none; user-select: none; }
  .floating .viewer-header:active { cursor: grabbing; }
  .floating-grip {
    display: grid;
    place-items: center;
    flex: none;
    width: 1.5rem;
    height: 1.75rem;
    margin-left: -4px;
    border-radius: var(--radius-sm);
    color: var(--muted-foreground);
    cursor: inherit;
  }
  .floating-grip:hover { color: var(--foreground); }
  .floating-grip:focus-visible { outline: var(--focus-ring); outline-offset: 0; }
  .viewer-header, .tile-header { display: flex; align-items: center; gap: 6px; }
  .viewer-header { padding: 6px var(--ui-gap); }
  .viewer-header h2 { flex: 1; min-width: 0; font-size: var(--type-small); font-weight: 650; }
  .share-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 17rem), 1fr));
    gap: 8px;
    padding: 0 var(--ui-gap) 8px;
    overflow: auto;
    min-height: 0;
  }
  .share-spotlight {
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-height: 0;
    padding: 0 var(--ui-gap) 8px;
    overflow: auto;
  }
  .share-spotlight video { max-height: 38dvh; }
  .share-strip {
    display: flex;
    gap: 8px;
    overflow-x: auto;
    padding-bottom: 2px;
  }
  .share-strip > div { flex: none; width: 11rem; }
  .share-strip .tile-header { min-height: 30px; padding: 2px 6px; }
  .share-strip video { max-height: 6.5rem; }
  .share-strip .join-share { min-height: 6.5rem; padding: 6px; }
  .share-strip .join-share-hint { display: none; }
  .grid-popout-note {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    padding: 8px var(--ui-gap);
    font-size: var(--type-small);
  }
  .grid-popout-note span { flex: 1; min-width: 12rem; color: var(--muted-foreground); }
  .share-tile {
    display: flex;
    flex-direction: column;
    min-width: 0;
    height: 100%;
    overflow: hidden;
    background: var(--card);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
  }
  .tile-header { padding: 4px 6px 4px 8px; min-height: 39px; }
  .tile-name { flex: 1; min-width: 0; font-size: var(--type-small); font-weight: 600; }
  .live-dot { flex: none; width: .45rem; height: .45rem; border-radius: 50%; background: var(--destructive); }
  .viewer-count { display: inline-flex; flex: none; align-items: center; gap: 4px; margin-right: 4px; color: var(--muted-foreground); font-size: var(--type-caption); font-variant-numeric: tabular-nums; }
  .header-divider { flex: none; width: 1px; height: 18px; margin: 0 2px; background: var(--border); }
  .tile-header :global(.stop-watching) { color: var(--muted-foreground); }
  .tile-header :global(.stop-watching:hover) { background: color-mix(in oklab, var(--destructive) 14%, transparent); color: var(--destructive); }
  .tile-placeholder {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: center;
    gap: 4px;
    min-height: 3rem;
    padding: 4px 6px;
    font-size: var(--type-small);
  }
  .join-share {
    display: flex;
    flex: 1;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 8px;
    width: 100%;
    min-height: 8rem;
    padding: 12px;
    border: 0;
    background: var(--muted);
    color: var(--foreground);
    cursor: pointer;
    font: inherit;
    text-align: center;
    transition: background-color 120ms ease-out;
  }
  .join-share:hover:not(:disabled) { background: var(--control-hover); }
  .join-share:focus-visible { outline: var(--focus-ring); outline-offset: -4px; }
  .join-share:disabled { cursor: not-allowed; opacity: .55; }
  .join-share-icon {
    display: grid;
    place-items: center;
    width: 2.5rem;
    height: 2.5rem;
    border: 1px solid var(--input);
    border-radius: 50%;
    color: var(--primary);
  }
  .join-share:hover:not(:disabled) .join-share-icon { border-color: var(--primary); }
  .join-share-copy { display: grid; gap: 2px; max-width: 22rem; min-width: 0; }
  .join-share-title { font-size: var(--type-small); font-weight: 650; }
  .join-share-hint { font-size: var(--type-caption); color: var(--muted-foreground); overflow-wrap: anywhere; }
  .tile-status { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; padding: 6px 8px; font-size: var(--type-small); }
  .tile-video { position: relative; display: flex; flex-direction: column; }
  .viewer-avatars {
    position: absolute;
    inset-inline-end: 6px;
    bottom: 6px;
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 3px 5px;
    border-radius: 999px;
    background: rgb(0 0 0 / .72);
    color: white;
  }
  .viewer-overflow { font-size: var(--type-caption); font-weight: 600; }
  .focus-preview { position: absolute; inset: 0; cursor: zoom-in; }
  .focus-preview.leave { cursor: zoom-out; }
  .focus-preview:focus-visible { outline: var(--focus-ring); outline-offset: -4px; }
  video { display: block; width: 100%; aspect-ratio: 16 / 9; max-height: 32dvh; background: #111; object-fit: contain; }
  /* Stands in for your own preview while Korero is in the background, at the same size as the video. */
  .preview-skeleton {
    position: relative;
    display: grid;
    place-items: center;
    width: 100%;
    aspect-ratio: 16 / 9;
    max-height: 32dvh;
    padding: 12px;
    background: #111;
    color: rgb(255 255 255 / .72);
    font-size: var(--type-small);
    text-align: center;
  }
  /* An opacity pulse runs on the compositor without repainting the tile. */
  .preview-skeleton::before {
    content: "";
    position: absolute;
    inset: 0;
    background: rgb(255 255 255 / .06);
    animation: preview-skeleton 1.8s ease-in-out infinite alternate;
  }
  .preview-skeleton span { position: relative; }
  @keyframes preview-skeleton { from { opacity: 0; } to { opacity: 1; } }
  @media (prefers-reduced-motion: reduce) { .preview-skeleton::before { animation: none; opacity: .5; } }
  .share-viewer p, .share-fullscreen p { padding: 6px var(--ui-gap); }
  .share-fullscreen {
    /* Keep the frameless window's drag region from swallowing clicks on the viewer. */
    -webkit-app-region: no-drag;
    position: fixed;
    inset: 0;
    margin: 0;
    padding: 0;
    width: 100%;
    max-width: none;
    height: 100%;
    max-height: none;
    color: var(--foreground);
  }
  .share-fullscreen:not([open]) { display: none; }
  .share-fullscreen button, .share-fullscreen [role="button"] { -webkit-app-region: no-drag; }
  .share-fullscreen .viewer-header, .share-fullscreen .tile-header { -webkit-app-region: no-drag; }
  .share-fullscreen .share-grid {
    flex: 1;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, max(18rem, 30%)), 1fr));
    grid-auto-rows: minmax(min(35dvh, 16rem), 1fr);
  }
  .share-fullscreen .share-grid.single { grid-template-columns: minmax(0, 1fr); }
  .share-fullscreen .tile-video { flex: 1; min-height: 0; }
  .share-fullscreen video,
  .share-fullscreen .preview-skeleton { flex: 1; height: 0; min-height: 0; max-height: none; aspect-ratio: auto; }
  @media (max-width: 560px) {
    .share-fullscreen .share-grid { grid-template-columns: 1fr; }
  }
  /* One stream fullscreen: the video fills the display and the controls float over its top edge. */
  .share-fullscreen.focused { background: #000; }
  .share-fullscreen.focused .share-grid { padding: 0; }
  .share-fullscreen.focused .share-tile { border: 0; border-radius: 0; background: transparent; }
  .share-fullscreen.focused video { background: #000; }
  .share-fullscreen.focused .viewer-header,
  .share-fullscreen.focused .tile-header {
    position: absolute;
    z-index: 1;
    left: 0;
    right: 0;
    background: color-mix(in oklab, var(--background) 82%, transparent);
    backdrop-filter: blur(8px);
    transition: opacity 160ms ease-out, translate 160ms ease-out;
  }
  .share-fullscreen.focused .viewer-header { top: 0; }
  .share-fullscreen.focused .tile-header { top: var(--chrome-height); border-bottom: 1px solid var(--border); }
  .share-fullscreen.focused .focus-preview.reveal { cursor: default; }
  .share-fullscreen.chrome-hidden, .share-fullscreen.chrome-hidden .focus-preview.reveal { cursor: none; }
  /* Tabbing into the controls keeps them up while they hold keyboard focus. */
  .share-fullscreen.chrome-hidden .viewer-header:not(:has(:focus-visible)),
  .share-fullscreen.chrome-hidden .tile-header:not(:has(:focus-visible)) {
    opacity: 0;
    translate: 0 calc(-1 * var(--chrome-height));
    pointer-events: none;
  }
  @media (prefers-reduced-motion: reduce) {
    .share-fullscreen.focused .viewer-header,
    .share-fullscreen.focused .tile-header { transition: opacity 160ms ease-out; translate: none !important; }
  }
</style>
