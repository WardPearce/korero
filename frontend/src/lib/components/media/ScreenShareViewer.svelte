<script lang="ts">
  import { _ } from "#lib/i18n";
  import { Portal } from "bits-ui";
  import { ExternalLink, GripVertical, LayoutGrid, Maximize, Minimize, PanelTop, Pencil, Play, Square, Volume2, VolumeX, X } from "@lucide/svelte";
  import { onDestroy, onMount, tick } from "svelte";
  import { SvelteMap } from "svelte/reactivity";
  import { Button } from "#lib/components/ui/button/index.js";
  import * as ContextMenu from "#lib/components/ui/context-menu/index.js";
  import { Root as Slider } from "#lib/components/ui/slider/index.js";
  import { openGridPopout, openScreenPopout, type ScreenPlayback } from "#lib/media/screen-popout";
  import { defaultScreenPlayback, getScreenPlayback, saveScreenPlayback } from "#lib/preferences";

  interface Share {
    id: string;
    title: string;
    stream?: MediaStream;
    loading: boolean;
    disabled: boolean;
    watch: () => Promise<void>;
    stop: () => Promise<void>;
  }

  interface OwnShare {
    id: string;
    title: string;
    stream: MediaStream;
    live: boolean;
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
    stream?: MediaStream;
    share?: Share;
    own?: OwnShare;
  }

  let { entries, own, visible, inlineTarget, error }: {
    entries: Share[];
    own: OwnShare[];
    visible: boolean;
    inlineTarget?: HTMLElement;
    error: string;
  } = $props();

  let fullscreenGrid = $state(false);
  let focusedShare = $state<string>();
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
  // Your own shares are only shown inline on the channel page. The floating
  // picture-in-picture on other pages shows other members' shares only.
  const tiles: Tile[] = $derived([
    ...(visible ? own.map((entry) => ({ id: entry.id, title: entry.title, live: entry.live, stream: entry.stream, own: entry })) : []),
    ...entries.map((share) => ({ id: share.id, title: share.title, live: true, stream: share.stream, share })),
  ]);
  const playing = $derived(tiles.filter(({ id, stream }) => stream && !popouts.has(id)));
  // When the whole grid is popped out to its own window, those streams render there
  // instead of inline (or in the floating picture-in-picture).
  const gridPoppedOut = $derived(Boolean(gridPopout));
  const inlinePlaying = $derived(gridPoppedOut ? [] : playing);
  // The floating in-app viewer omits streams that were popped out to their own window:
  // they live only there until they are returned to the app.
  const active = $derived(tiles.filter((tile) => (tile.stream || tile.share?.loading) && !popouts.has(tile.id) && !gridPoppedOut));
  // Shares the user dismissed from the floating PiP. They keep streaming in the background and
  // reappear when the viewer returns inline.
  const floatingTiles = $derived(floatingDismissed ? [] : active);
  const focusedTile = $derived(inlinePlaying.find(({ id }) => id === focusedShare));
  const stage = $derived(focusedTile ? [focusedTile] : inlinePlaying);
  // The grid pop-up shows every stream, including your own share, even on pages
  // where the inline or floating viewer hides it.
  const popoutTiles = $derived([
    ...own.map((entry) => ({ id: entry.id, title: entry.title, stream: entry.stream, stoppable: false })),
    ...entries.map((share) => ({ id: share.id, title: share.title, stream: share.stream, stoppable: true })),
  ].filter((tile) => tile.stream && !popouts.has(tile.id)));

  $effect(() => {
    for (const [id, popup] of popouts) {
      if (!tiles.some((tile) => tile.id === id && tile.stream === popup.stream)) popup.close();
    }
    for (const id of playback.keys()) {
      if (!tiles.some((tile) => tile.id === id && tile.stream)) playback.delete(id);
    }
    if (focusedShare && !focusedTile) focusedShare = undefined;
    if (fullscreenGrid && !playing.length) fullscreenGrid = false;
    if (gridPopout && !popoutTiles.length) gridPopout.close();
  });

  // Keep the grid pop-up window in sync: streams appear and disappear there as they
  // start and stop, and mute/volume changes in the app follow.
  $effect(() => {
    const popup = gridPopout;
    if (!popup) return;
    popup.setTiles(popoutTiles.map(({ id, title, stream, stoppable }) => ({ id, title, stream: stream!, stoppable, ...playbackFor(id) })));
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
    const settings = playbackFor(id);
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
      tile.share?.stop);
    if (popup) popouts.set(tile.id, { ...popup, stream: tile.stream });
    else popoutError = $_("screen.viewer.popoutError");
  }

  function popOutGrid() {
    if (gridPopout || !popoutTiles.length) return;
    popoutError = "";
    const popup = openGridPopout($_("screen.viewer.title"), () => {
      gridPopout = undefined;
    }, (id) => {
      const share = entries.find(({ id: shareId }) => shareId === id);
      if (share) void share.stop();
    });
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
    fullscreenDialog = dialog;
    dialog.showModal();
    return () => {
      dialog.close();
      fullscreenDialog = undefined;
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

{#snippet tileContent(tile: Tile, canFocus: boolean)}
  {@const id = tile.id}
  {@const stream = tile.stream}
  {@const popup = popouts.get(id)}
  {@const volumeLabelId = `${id}-volume`}
  <ContextMenu.Root>
    <ContextMenu.Trigger class="block min-w-0">
      <article class="share-tile" aria-label={tile.title}>
        <header class="tile-header">
          {#if tile.live}<span class="live-dot" aria-label={$_("screen.viewer.live")} role="img"></span>{/if}
          <span class="tile-name truncate" title={tile.title}>{tile.title}</span>
          {#if tile.stream && !popup}
            {#if canFocus}
              <Button size="icon-sm" variant="ghost" data-fullscreen={tile.id}
                aria-label={$_("screen.viewer.fullscreenNamed", { name: tile.title })} title={$_("screen.viewer.fullscreenInApp")} onclick={() => focusShare(id)}>
                <Maximize aria-hidden="true" />
              </Button>
            {/if}
            <Button size="icon-sm" variant="ghost" aria-label={$_("screen.viewer.popOutNamed", { name: tile.title })} title={$_("screen.viewer.separateWindow")}
              onclick={() => popOut(tile)}>
              <ExternalLink aria-hidden="true" />
            </Button>
          {/if}
          {#if tile.own}
            {#if tile.own.audio}
              {@const audio = tile.own.audio}
              <Button size="icon-sm" variant="ghost" aria-pressed={audio.muted}
                aria-label={audio.muted ? $_("screen.viewer.unmuteShareAudioNamed", { name: tile.title }) : $_("screen.viewer.muteShareAudioNamed", { name: tile.title })}
                title={audio.muted ? $_("screen.viewer.unmuteShareAudio") : $_("screen.viewer.muteShareAudio")} onclick={audio.toggleMute}>
                {#if audio.muted}<VolumeX aria-hidden="true" />{:else}<Volume2 aria-hidden="true" />{/if}
              </Button>
            {/if}
            <Button size="icon-sm" variant="ghost" aria-label={$_("admin.editNamed", { name: tile.title })} title={$_("screen.viewer.edit")} onclick={tile.own.edit}>
              <Pencil aria-hidden="true" />
            </Button>
            <Button size="icon-sm" variant="ghost" aria-label={$_("screen.viewer.stopSharingNamed", { name: tile.title })} title={$_("screen.viewer.stopSharing")} onclick={tile.own.stop}>
              <Square aria-hidden="true" />
            </Button>
          {:else if tile.share && (tile.stream || tile.share.loading)}
            <Button size="sm" variant="ghost" aria-label={$_("screen.viewer.stopWatchingNamed", { name: tile.title })}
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
        {:else if stream}
          <div class="tile-video">
            <video autoplay playsinline aria-label={tile.title}
              {@attach (node) => attachStream(node, id, stream)}></video>
            {#if canFocus}
              <button type="button" class="focus-preview" aria-label={$_("screen.viewer.focusNamed", { name: tile.title })}
                onclick={() => focusShare(id)}></button>
            {:else if fullscreenGrid}
              <button type="button" class="focus-preview leave" aria-label={$_("screen.viewer.backToGrid")}
                onclick={backToGrid}></button>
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
    <ContextMenu.Content class="max-w-[calc(100vw-1rem)]" portalProps={{ to: fullscreenDialog ?? "body" }}>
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
      {#if tile.share && (stream || tile.share.loading || popup)}
        <ContextMenu.Separator />
        <ContextMenu.Item onSelect={() => tile.share?.stop()}>
          <X aria-hidden="true" /> {$_("screenPopout.stopWatching")}
        </ContextMenu.Item>
      {/if}
    </ContextMenu.Content>
  </ContextMenu.Root>
{/snippet}

{#snippet errors()}
  {#if error}<p class="form-error" role="alert">{error}</p>{/if}
  {#if popoutError}<p class="form-error" role="alert">{popoutError}</p>{/if}
{/snippet}

{#if (fullscreenGrid || focusedTile) && stage.length}
  <dialog class="share-fullscreen" aria-label={$_("screen.viewer.fullscreenLabel")} {@attach showFullscreen}
    oncancel={(event) => { event.preventDefault(); void exitFullscreen(); }}>
    <header class="viewer-header">
      <h2 class="truncate">{focusedTile?.title ?? $_("screen.viewer.title")}</h2>
      {#if fullscreenGrid}
        {#if focusedTile}
          <Button size="sm" variant="outline" data-back-to-grid onclick={backToGrid}>
            <LayoutGrid aria-hidden="true" /> {$_("screen.viewer.backToGrid")}
          </Button>
        {/if}
        <Button size="sm" variant="outline" aria-label={$_("screen.viewer.popOutAll")} title={$_("screen.viewer.separateWindow")} onclick={popOutGrid}>
          <ExternalLink aria-hidden="true" /> {$_("screen.viewer.popOut")}
        </Button>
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
        {@render tileContent(tile, !focusedTile)}
      {/each}
    </div>
  </dialog>
{:else if (visible && (tiles.length || error || popoutError)) || floatingTiles.length}
  <Portal to={visible && inlineTarget ? inlineTarget : "body"} disabled={visible && !inlineTarget}>
    <section class={["share-viewer", { floating: !visible, moved: !visible && floatingPosition }]} aria-label={$_("screen.viewer.sharing")}
      bind:this={inlineViewer}
      style:left={!visible && floatingPosition ? `${floatingPosition.x}px` : undefined}
      style:top={!visible && floatingPosition ? `${floatingPosition.y}px` : undefined}
      {@attach (node) => visible ? undefined : watchFloatingSize(node)}>
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <header class="viewer-header" onpointerdown={startFloatingDrag} onpointermove={moveFloatingDrag}
        onlostpointercapture={endFloatingDrag}>
        {#if !visible}
          <button type="button" class="floating-grip" data-floating-grip aria-label={$_("screen.viewer.move")}
            title={$_("screen.viewer.moveHint")} onkeydown={floatingKey}>
            <GripVertical size={16} aria-hidden="true" />
          </button>
        {/if}
        <h2>{$_("screen.viewer.title")}</h2>
        {#if inlinePlaying.length > 1}
          <Button size="sm" variant="outline" data-fullscreen="true" onclick={openFullscreenGrid}>
            <Maximize aria-hidden="true" /> {$_("screen.viewer.fullscreenGrid")}
          </Button>
        {/if}
        {#if inlinePlaying.length && !gridPopout}
          <Button size="sm" variant="outline" aria-label={$_("screen.viewer.popOutAll")} title={$_("screen.viewer.separateWindow")} onclick={popOutGrid}>
            <ExternalLink aria-hidden="true" /> {$_("screen.viewer.popOut")}
          </Button>
        {/if}
        {#if !visible}
          <Button size="icon-sm" variant="ghost" aria-label={$_("screen.viewer.close")} title={$_("window.close")}
            onclick={() => floatingDismissed = true}>
            <X aria-hidden="true" />
          </Button>
        {/if}
      </header>
      {#if gridPopout}
        <div class="grid-popout-note">
          <span>{$_("screen.viewer.openElsewhere")}</span>
          <Button size="sm" variant="outline" onclick={() => gridPopout?.focus()}>{$_("screen.viewer.showWindow")}</Button>
          <Button size="sm" variant="ghost" onclick={() => gridPopout?.close()}><PanelTop aria-hidden="true" /> {$_("screenPopout.returnToApp")}</Button>
        </div>
      {:else}
        <div class="share-grid">
          {#each (visible ? tiles : floatingTiles) as tile (tile.id)}
            {@render tileContent(tile, true)}
          {/each}
        </div>
      {/if}
      {@render errors()}
    </section>
  </Portal>
{/if}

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
  .floating {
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
  .focus-preview { position: absolute; inset: 0; cursor: zoom-in; }
  .focus-preview.leave { cursor: zoom-out; }
  .focus-preview:focus-visible { outline: var(--focus-ring); outline-offset: -4px; }
  video { display: block; width: 100%; aspect-ratio: 16 / 9; max-height: 32dvh; background: #111; object-fit: contain; }
  .share-viewer p, .share-fullscreen p { padding: 6px var(--ui-gap); }
  .share-fullscreen {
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
  .share-fullscreen .share-grid {
    flex: 1;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, max(18rem, 30%)), 1fr));
    grid-auto-rows: minmax(min(35dvh, 16rem), 1fr);
  }
  .share-fullscreen .share-grid.single { grid-template-columns: minmax(0, 1fr); }
  .share-fullscreen .tile-video { flex: 1; min-height: 0; }
  .share-fullscreen video { flex: 1; height: 0; min-height: 0; max-height: none; aspect-ratio: auto; }
  @media (max-width: 560px) {
    .share-fullscreen .share-grid { grid-template-columns: 1fr; }
  }
</style>
