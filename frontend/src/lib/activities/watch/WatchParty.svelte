<script lang="ts">
  import { untrack } from "svelte";
  import { prefersReducedMotion } from "svelte/motion";
  import { fade } from "svelte/transition";
  import { desktopApp, watchDesktop } from "#lib/connection/platform";
  import { ArrowDown, ArrowUp, Film, ListVideo, Maximize, Minimize, Pause, Play, Plus, RefreshCw, Settings2, SkipBack, SkipForward, Trash2, Volume2, VolumeX } from "@lucide/svelte";
  import type { WatchItem, WatchView } from "korero-chat/source";
  import { _ } from "#lib/i18n";
  import IconButton from "#lib/components/IconButton.svelte";
  import Modal from "#lib/components/Modal.svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import type { ActivityRendererProps } from "../catalog";
  import { formatPlaybackTime, PlaybackClock, PlaybackSync, type PlaybackAdapter } from "./playback";
  import { attachPlayback } from "./providers";

  let { detail, accountId, act, sampleClock }: ActivityRendererProps = $props();
  const view = $derived(detail.view as WatchView);
  const generation = $derived(view.generation);
  const item = $derived(view.queue.find(({ id }) => id === view.current));
  const index = $derived(view.queue.findIndex(({ id }) => id === view.current));
  const canControl = $derived(detail.you.controlling && (view.controls === "everyone" || accountId === view.controllerId));
  const canAdd = $derived(detail.you.controlling && (view.additions === "everyone" || canControl));
  const canAdminister = $derived(detail.permissions.administer);
  let container: HTMLDivElement;
  let playerCard: HTMLElement;
  const fullscreenControlsDelay = 2400;
  let fullscreen = $state(false);
  let controlsVisible = $state(true);
  let hideControlsTimer: ReturnType<typeof setTimeout> | undefined;
  let showProviderControls = $state(false);
  let requestUrl = $state("");
  let error = $state(false);
  let clear = $state(false);
  let clearRevision: number;
  let wide = $state(false);
  let volume = $state(1);
  let muted = $state(false);
  let status = $state("loading");
  let blocked = $state(false);
  let failed = $state(false);
  let position = $state(0);
  let duration = $state(0);
  let seeking = $state<number | null>(null);
  let rates = $state.raw<readonly number[]>([]);
  const elapsed = $derived(Math.min(duration || Infinity, Math.max(0, seeking ?? (item ? position : 0))));
  const progress = $derived(duration ? elapsed / duration * 100 : 0);
  const elapsedLabel = $derived(formatPlaybackTime(elapsed));
  const durationLabel = $derived(duration ? formatPlaybackTime(duration) : "–:–");
  let retry = $state(0);
  let adapter: PlaybackAdapter | undefined;
  let sync = new PlaybackSync();
  let appliedSeek = 0;
  let endGeneration = -1;
  let endReportAt = -Infinity;
  const clock = new PlaybackClock();

  function label(entry: WatchItem) {
    return entry.source.provider === "youtube"
      ? $_("activities.watch.youtubeItem", { id: entry.source.videoId })
      : $_("activities.watch.directItem", { host: new URL(entry.source.url).hostname });
  }

  async function send(action: Record<string, unknown>) {
    error = false;
    try { await act(action); return true; }
    catch { error = true; return false; }
  }

  function playback(type: string, fields: Record<string, unknown> = {}) {
    return send({ type, generation: view.generation, ...fields });
  }

  function changePermissions(key: "controls" | "additions", value: string) {
    void send({ type: "permissions", settings: { controls: view.controls, additions: view.additions, [key]: value } });
  }

  function update(resume = false) {
    if (!adapter || failed) return;
    const sample = adapter.sample();
    if (sample) {
      position = sample.position;
      duration = sample.duration;
      if (sample.rates.join() !== rates.join()) rates = sample.rates;
    }
    const now = performance.now();
    status = sync.reconcile(adapter, view, Date.now() + clock.offset, now, {
      seekNow: resume || appliedSeek !== view.seekRevision,
      resume,
      blocked,
    });
    if (sample) appliedSeek = view.seekRevision;
    if (sample?.ended && view.status === "playing" && accountId === view.controllerId && detail.you.controlling &&
        sample.duration > 0 && (endGeneration !== view.generation || now - endReportAt > 3000)) {
      endGeneration = view.generation;
      endReportAt = now;
      void playback("ended", { duration: sample.duration });
    }
  }

  function maintainPlayer(element: HTMLDivElement) {
    container = element;
    try {
      const v = localStorage.getItem("korero-watch-volume");
      if (v !== null && Number.isFinite(Number(v))) volume = Math.max(0, Math.min(1, Number(v)));
      muted = localStorage.getItem("korero-watch-muted") === "true";
    } catch { /* Storage can be unavailable. */ }
    clock.offset = detail.serverTime - Date.now();
    let active = true;
    let stopPointer: (() => void) | undefined;
    if (desktopApp()) void watchDesktop<undefined>("korero:fullscreen-pointer", revealControls).then((stop) => {
      if (active) stopPointer = stop;
      else stop();
    }).catch(() => {});
    const calibrate = () => {
      const sent = performance.now();
      void sampleClock().then((offset) => {
        if (active) clock.observe(offset, performance.now() - sent, performance.now());
      }).catch(() => {});
    };
    calibrate();
    const timer = setInterval(update, 400);
    const clockTimer = setInterval(calibrate, 30_000);
    return () => {
      active = false;
      clearInterval(timer);
      clearInterval(clockTimer);
      clearTimeout(hideControlsTimer);
      stopPointer?.();
    };
  }

  $effect(() => {
    generation;
    retry;
    const source = untrack(() => item?.source);
    const nativeControls = source?.provider === "youtube" && showProviderControls;
    return untrack(() => {
      sync = new PlaybackSync();
      appliedSeek = view.seekRevision;
      status = "loading";
      blocked = failed = false;
      seeking = null;
      position = duration = 0;
      rates = [];
      if (!source) return;
      const player = attachPlayback(container, source, { title: label(item!), nativeControls }, (state) => {
        blocked = state === "blocked";
        failed = state === "error";
        update();
      });
      adapter = player;
      adapter.volume(volume, muted);
      return () => { adapter = undefined; player.dispose(); };
    });
  });

  $effect(() => {
    // Queue changes keep the playback anchor, so they do not trigger a seek.
    view.timestamp;
    view.status;
    view.rate;
    view.seekRevision;
    untrack(() => update());
  });

  function setVolume(next: number, mute: boolean) {
    volume = next;
    muted = mute;
    adapter?.volume(volume, muted);
    try {
      localStorage.setItem("korero-watch-volume", String(volume));
      localStorage.setItem("korero-watch-muted", String(muted));
    } catch { /* The volume still applies to this session. */ }
  }

  async function add(event: SubmitEvent) {
    event.preventDefault();
    const url = requestUrl.trim();
    if (url && await send({ type: "add", url }) && requestUrl.trim() === url) requestUrl = "";
  }

  function measureWorkspace(element: HTMLDivElement) {
    const observer = new ResizeObserver(([entry]) => { wide = (entry?.contentRect.width ?? 0) >= 768; });
    observer.observe(element);
    return () => observer.disconnect();
  }

  function revealControls() {
    if (!fullscreen) return;
    controlsVisible = true;
    clearTimeout(hideControlsTimer);
    hideControlsTimer = setTimeout(() => {
      if (!playerCard.querySelector(".player-panel :focus-visible")) controlsVisible = false;
    }, fullscreenControlsDelay);
  }

  function syncFullscreen() {
    fullscreen = document.fullscreenElement === playerCard;
    if (fullscreen) revealControls();
    else {
      clearTimeout(hideControlsTimer);
      controlsVisible = true;
    }
  }

  function changeFullscreen() {
    if (document.fullscreenElement === playerCard) void document.exitFullscreen().catch(() => {});
    else void playerCard.requestFullscreen?.().catch(() => {});
  }

  function resync() {
    blocked = false;
    if (failed) retry += 1;
    else update(true);
  }
</script>

<svelte:window onkeydown={revealControls} />
<svelte:document onvisibilitychange={() => { if (!document.hidden) update(); }} onfullscreenchange={syncFullscreen} />

<div class="watch-workspace" {@attach measureWorkspace}>
  <section class="watch-main" aria-label={$_("activities.watch.media")} bind:this={playerCard}
    onpointermove={revealControls} onpointerdown={revealControls} onfocusin={revealControls} onfocusout={revealControls}>
    <div class="screen">
      <div class="player" {@attach (element) => untrack(() => maintainPlayer(element))}></div>
      {#if !item}
        <div class="screen-message">
          <Film size={30} aria-hidden="true" />
          <p>{$_("activities.watch.empty")}</p>
        </div>
      {/if}
    </div>

    {#if !fullscreen || controlsVisible}
      <div class="player-panel" transition:fade={{ duration: prefersReducedMotion.current ? 0 : 180 }}>
        <div class="media-heading">
          <h3 class="truncate" title={item ? label(item) : undefined}>{item ? label(item) : $_("activities.watch.media")}</h3>
          {#if item}
            <p class="sync-status" class:synced={!failed && status === "synced"} aria-live="polite">
              <span aria-hidden="true"></span>{$_(`activities.watch.status.${failed ? "error" : status}`)}
            </p>
          {/if}
        </div>
        {#if error}<p role="alert" class="form-error">{$_("activities.watch.actionError")}</p>{/if}
        <div class="timeline">
          <span class="time" aria-hidden="true">{elapsedLabel}</span>
          <input class="seek" type="range" min={0} max={duration || Math.max(1, elapsed)} step={0.1} value={elapsed}
            style:--progress={`${progress}%`} aria-label={$_("activities.watch.seek")}
            aria-valuetext={duration ? $_("activities.watch.seekTime", { elapsed: elapsedLabel, total: durationLabel }) : elapsedLabel}
            disabled={!canControl || !item || !duration} oninput={(event) => { seeking = event.currentTarget.valueAsNumber; }}
            onchange={(event) => {
              const target = event.currentTarget.valueAsNumber;
              void playback("seek", { position: target }).finally(() => { seeking = null; });
            }} />
          <span class="time" aria-hidden="true">{durationLabel}</span>
        </div>

        <div class="player-actions">
          <div class="controls transport" role="group" aria-label={$_("activities.watch.sharedControls")}>
            <IconButton label={$_("activities.watch.previous")} disabled={!canControl || index < 1} onclick={() => void playback("previous")}><SkipBack size={17} /></IconButton>
            <Button size="icon" aria-label={$_(`activities.watch.${view.status === "playing" ? "pause" : "play"}`)}
              disabled={!canControl || !item} onclick={() => {
                if (view.status !== "playing" && blocked) { blocked = false; adapter?.play(); }
                void playback(view.status === "playing" ? "pause" : "play");
              }}>
              {#if view.status === "playing"}<Pause size={19} />{:else}<Play size={19} />{/if}
            </Button>
            <IconButton label={$_("activities.watch.next")} disabled={!canControl || index < 0 || index >= view.queue.length - 1}
              onclick={() => void playback("skip")}><SkipForward size={17} /></IconButton>
            {#if rates.length > 1}
              <select class="speed" aria-label={$_("activities.watch.speed")} value={view.rate} disabled={!canControl}
                onchange={(event) => void playback("rate", { rate: Number(event.currentTarget.value) })}>
                {#each rates as rate (rate)}<option value={rate}>{rate}×</option>{/each}
              </select>
            {/if}
          </div>
          <div class="controls local-controls" role="group" aria-label={$_("activities.watch.localControls")}>
            <div class="controls audio-controls">
              <IconButton label={$_(`activities.watch.${muted ? "unmute" : "mute"}`)} onclick={() => setVolume(volume, !muted)}>
                {#if muted}<VolumeX size={17} />{:else}<Volume2 size={17} />{/if}
              </IconButton>
              <input class="volume" type="range" min={0} max={1} step={0.01} value={muted ? 0 : volume} aria-label={$_("activities.watch.volume")}
                oninput={(event) => setVolume(event.currentTarget.valueAsNumber, false)} />
            </div>
            {#if item?.source.provider === "youtube"}
              <IconButton label={$_("activities.watch.providerControls")} active={showProviderControls} disabled={!item}
                onclick={() => { showProviderControls = !showProviderControls; }}><Settings2 size={17} /></IconButton>
            {/if}
            {#if blocked || failed}
              <Button variant="outline" disabled={!item} onclick={resync}><RefreshCw size={16} />
                {$_(`activities.watch.${blocked ? "resumeLocal" : "retry"}`)}
              </Button>
            {:else}
              <IconButton label={$_("activities.watch.resync")} disabled={!item} onclick={resync}><RefreshCw size={17} /></IconButton>
            {/if}
            <IconButton label={$_(`activities.watch.${fullscreen ? "exitFullscreen" : "fullscreen"}`)} disabled={!item}
              onclick={changeFullscreen}>
              {#if fullscreen}<Minimize size={17} />{:else}<Maximize size={17} />{/if}
            </IconButton>
          </div>
        </div>
      </div>
    {:else}
      <div class="fullscreen-reveal" aria-hidden="true"></div>
    {/if}
  </section>

  <details class="queue" open={wide || !item}>
    <summary><ListVideo size={17} aria-hidden="true" />{$_("activities.watch.queue", { count: view.queue.length })}</summary>
    {#if canAdd}
      <form onsubmit={add}>
        <input aria-label={$_("activities.watch.url")} placeholder={$_("activities.watch.url")} type="url" maxlength={view.maxUrlBytes} bind:value={requestUrl} required />
        <Button size="icon" aria-label={$_("activities.watch.add")} type="submit"><Plus size={18} /></Button>
      </form>
    {/if}
    <ol>
      {#each view.queue as queued, at (queued.id)}
        <li class:current={queued.id === view.current}>
          <span class="queue-label"><strong>{label(queued)}</strong><small>{$_("activities.watch.addedBy", { name: queued.addedByName })}</small></span>
          {#if canControl}
            <div class="controls">
              <IconButton label={$_("activities.watch.playItem", { name: label(queued) })} onclick={() => void send({ type: "playItem", id: queued.id })}><Play size={16} /></IconButton>
              <IconButton label={$_("activities.watch.up")} disabled={at === 0}
                onclick={() => void send({ type: "move", id: queued.id, index: at - 1, queueRevision: view.queueRevision })}><ArrowUp size={16} /></IconButton>
              <IconButton label={$_("activities.watch.down")} disabled={at === view.queue.length - 1}
                onclick={() => void send({ type: "move", id: queued.id, index: at + 1, queueRevision: view.queueRevision })}><ArrowDown size={16} /></IconButton>
              <IconButton label={$_("activities.watch.remove")} onclick={() => void send({ type: "remove", id: queued.id })}><Trash2 size={16} /></IconButton>
            </div>
          {/if}
        </li>
      {/each}
    </ol>
    {#if canControl && view.queue.length}<Button variant="outline" onclick={() => { clearRevision = view.queueRevision; clear = true; }}>{$_("activities.watch.clear")}</Button>{/if}
    {#if canAdminister}
      <label>{$_("activities.watch.whoControls")}
        <select value={view.controls} onchange={(event) => changePermissions("controls", event.currentTarget.value)}>
          <option value="organiser">{$_("activities.watch.organiser")}</option>
          <option value="everyone">{$_("activities.watch.everyone")}</option>
        </select>
      </label>
      <label>{$_("activities.watch.whoAdds")}
        <select value={view.additions} onchange={(event) => changePermissions("additions", event.currentTarget.value)}>
          <option value="organiser">{$_("activities.watch.controllers")}</option>
          <option value="everyone">{$_("activities.watch.everyone")}</option>
        </select>
      </label>
    {/if}
  </details>
</div>

<Modal bind:open={clear} title={$_("activities.watch.clear")} description={$_("activities.watch.clearDescription")}>
  <Button variant="destructive" onclick={() => { clear = false; void send({ type: "clear", queueRevision: clearRevision }); }}>
    {$_("activities.watch.clear")}
  </Button>
</Modal>

<style>
  .watch-workspace { display: grid; align-items: start; gap: var(--ui-gap); grid-template-columns: minmax(0, 1fr); }
  .watch-main, .queue { min-width: 0; border: 1px solid var(--border); border-radius: var(--radius-lg); background: var(--card); }
  .watch-main { overflow: hidden; }
  .screen { position: relative; overflow: hidden; background: #101014; color: white; aspect-ratio: 16 / 9; min-height: 200px; }
  .player, .player :global(video), .player :global(iframe) { width: 100%; height: 100%; border: 0; display: block; }
  .player { position: absolute; inset: 0; }
  .player :global(video) { object-fit: contain; }
  .screen-message { position: absolute; inset: 0; display: grid; place-content: center; justify-items: center; gap: .7rem; padding: 1rem; text-align: center; }
  .screen-message :global(svg) { color: color-mix(in srgb, var(--primary) 70%, white); }
  .player-panel { display: grid; gap: .6rem; padding: .8rem clamp(.7rem, 2cqi, 1.15rem) .95rem; }
  .media-heading { display: flex; flex-wrap: wrap; align-items: baseline; justify-content: space-between; gap: .3rem .65rem; }
  h3 { min-width: 0; font-weight: 650; }
  .sync-status { display: flex; align-items: baseline; gap: .4rem; color: var(--muted-foreground); font-size: var(--type-caption); }
  .sync-status span { align-self: center; width: .42rem; height: .42rem; border-radius: 50%; background: currentColor; }
  .sync-status.synced { color: var(--success); }
  .timeline { display: grid; grid-template-columns: auto minmax(3rem, 1fr) auto; align-items: center; gap: clamp(.35rem, 1.6cqi, .8rem); }
  .time { color: var(--muted-foreground); font-size: var(--type-small); font-variant-numeric: tabular-nums; }
  .seek { width: 100%; height: 1.85rem; cursor: pointer; appearance: none; background: transparent; }
  .seek:disabled { cursor: default; }
  .seek::-webkit-slider-runnable-track {
    height: .3rem; border-radius: 1rem;
    background: linear-gradient(to right, var(--primary) 0 var(--progress), var(--border) var(--progress) 100%);
  }
  .seek::-moz-range-track {
    height: .3rem; border-radius: 1rem;
    background: linear-gradient(to right, var(--primary) 0 var(--progress), var(--border) var(--progress) 100%);
  }
  .seek::-webkit-slider-thumb {
    appearance: none; width: .88rem; height: .88rem; margin-top: -.29rem; border-radius: 50%; background: var(--primary);
  }
  .seek::-moz-range-thumb { width: .88rem; height: .88rem; border: 0; border-radius: 50%; background: var(--primary); }
  .player-actions { display: flex; align-items: center; flex-wrap: wrap; justify-content: space-between; gap: .55rem .8rem; }
  .controls, form { display: flex; align-items: center; flex-wrap: wrap; gap: .35rem; }
  .local-controls { justify-content: flex-end; }
  .audio-controls { flex-wrap: nowrap; }
  .volume { width: clamp(2.6rem, 12cqi, 5.5rem); accent-color: var(--primary); }
  .speed { min-height: var(--control-height); max-width: 5.2rem; }
  form input { flex: 1; min-width: 5rem; }
  input[type="url"], select { padding: .4rem; border: 1px solid var(--border); border-radius: var(--radius-sm); background: var(--background); color: var(--foreground); }
  .queue { padding: .75rem; }
  .queue summary { cursor: pointer; font-weight: 650; }
  .queue summary :global(svg) { display: inline; margin-inline: .2rem .45rem; vertical-align: text-bottom; color: var(--muted-foreground); }
  .queue[open] > :not(summary) { margin-top: .65rem; }
  .queue ol { display: grid; gap: .35rem; max-height: 45vh; overflow: auto; margin: 0; padding: 0; list-style: none; }
  .queue li { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: .25rem; padding: .45rem; border-radius: var(--radius-sm); }
  .queue-label, .queue label { display: grid; gap: .25rem; overflow-wrap: anywhere; }
  .queue small { color: var(--muted-foreground); }
  .queue li.current { background: var(--muted); }
  .watch-main:fullscreen {
    display: flex; flex-direction: column; border: 0; border-radius: 0; overflow: auto; background: #101014;
  }
  .watch-main:fullscreen .screen { flex: 1; min-width: 0; aspect-ratio: auto; }
  .watch-main:fullscreen .player-panel {
    width: min(100%, 70rem); align-self: center; flex-shrink: 0; background: var(--card);
  }
  /* Keep a pointer target outside the cross-origin player for browser clients. */
  .fullscreen-reveal { width: 100%; flex: 0 0 12px; }
  @container activity (min-width: 48rem) { .watch-workspace { grid-template-columns: minmax(0, 1fr) minmax(15rem, 28%); } }
</style>
