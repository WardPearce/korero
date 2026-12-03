<script lang="ts">
  import { untrack } from "svelte";
  import { ArrowDown, ArrowUp, Film, ListVideo, Play, Plus, RefreshCw, SkipBack, SkipForward, Trash2 } from "@lucide/svelte";
  import { expectedPlayback, type WatchItem, type WatchView } from "korero-chat/source";
  import { _ } from "#lib/i18n";
  import { desktopApp, watchDesktop } from "#lib/connection/platform";
  import IconButton from "#lib/components/IconButton.svelte";
  import Modal from "#lib/components/Modal.svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import type { ActivityRendererProps } from "../catalog";
  import { PlaybackClock, PlaybackSync, type PlaybackAdapter, type PlaybackSample } from "./playback";
  import { connectPlayerUi, prepareSkin, updateSkin } from "./player-ui";
  import { attachPlayback } from "./providers";
  import { loadSponsors, sponsorAt, type SponsorSegment } from "./sponsor-block";

  let { detail, accountId, act, sampleClock }: ActivityRendererProps = $props();
  const view = $derived(detail.view as WatchView);
  const generation = $derived(view.generation);
  const item = $derived(view.queue.find(({ id }) => id === view.current));
  const youtube = $derived(item?.source.provider === "youtube");
  const index = $derived(view.queue.findIndex(({ id }) => id === view.current));
  const canControl = $derived(detail.you.controlling && (view.controls === "everyone" || accountId === view.controllerId));
  const canAdd = $derived(detail.you.controlling && (view.additions === "everyone" || canControl));
  const canAdminister = $derived(detail.permissions.administer);
  const isController = $derived(detail.you.controlling && accountId === view.controllerId);
  const sponsorVideo = $derived(view.skipSponsors && isController && item?.source.provider === "youtube" ? item.source.videoId : undefined);
  let container: HTMLDivElement;
  let stage: HTMLDivElement;
  let skin = $state<HTMLElement>();
  let playerUi = $state<HTMLElementTagNameMap["watch-party-player"]>();
  let fullscreenError = $state(false);
  let requestUrl = $state("");
  let error = $state(false);
  let clear = $state(false);
  let clearRevision: number;
  let wide = $state(false);
  const queueOpenByDefault = $derived(wide || !item);
  let volume = 1;
  let muted = false;
  let status = $state("loading");
  let blocked = $state(false);
  let failed = $state(false);
  const playerNotice = $derived(error ? "actionError" : fullscreenError ? "fullscreenError"
    : failed ? "status.error" : blocked ? "status.blocked" : undefined);
  let position = $state(0);
  let duration = $state(0);
  let seeking = $state<number | null>(null);
  let dragging = false;
  let cancelledDrag = false;
  let pendingSeek = $state.raw<{ position: number; stateRevision?: number } | null>(null);
  let rates = $state.raw<readonly number[]>([]);
  const canSeek = $derived(canControl && !!item && duration > 0 && !failed);
  const elapsed = $derived(Math.min(duration || Infinity, Math.max(0,
    (canSeek ? seeking ?? pendingSeek?.position : undefined) ?? (item ? position : 0))));
  let retry = $state(0);
  let savingSponsorSetting = $state(false);
  let sponsors: { videoId: string; segments: SponsorSegment[] } | undefined;
  let lastSponsorSkip: { generation: number; seekRevision: number; end: number } | undefined;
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
    try { return await act(action); }
    catch { error = true; return undefined; }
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
    const sharedSeek = appliedSeek !== view.seekRevision;
    const serverTime = Date.now() + clock.offset;
    status = sync.reconcile(adapter, view, serverTime, now, {
      seekNow: resume || sharedSeek,
      resume,
      blocked,
    });
    if (sample && sharedSeek) {
      appliedSeek = view.seekRevision;
      position = adapter.sample()?.position ?? sample.position;
    }
    if (pendingSeek?.stateRevision !== undefined && detail.stateRevision >= pendingSeek.stateRevision) {
      pendingSeek = null;
    }
    if (sample && !sharedSeek) skipSponsor(sample, serverTime);
    if (sample?.ended && view.status === "playing" && isController &&
        sample.duration > 0 && (endGeneration !== view.generation || now - endReportAt > 3000)) {
      endGeneration = view.generation;
      endReportAt = now;
      void playback("ended", { duration: sample.duration });
    }
  }

  function skipSponsor(sample: PlaybackSample, serverTime: number) {
    if (!sponsorVideo || sponsors?.videoId !== sponsorVideo || view.status !== "playing" ||
        blocked || sample.paused || sample.buffering || sample.ended || dragging || pendingSeek) return;
    const sharedPosition = expectedPlayback(view, serverTime);
    if (Math.abs(sample.position - sharedPosition) >= 1) return;
    const segment = sponsorAt(sponsors.segments, Math.min(sample.position, sharedPosition), sample.duration);
    if (!segment || Math.max(sample.position, sharedPosition) >= segment.end) return;
    if (lastSponsorSkip?.generation === generation && lastSponsorSkip.seekRevision === view.seekRevision && lastSponsorSkip.end === segment.end) return;
    lastSponsorSkip = { generation, seekRevision: view.seekRevision, end: segment.end };
    void act({ type: "skipSponsor", ...lastSponsorSkip, start: segment.start }).catch(() => {});
  }

  $effect(() => {
    const videoId = sponsorVideo;
    sponsors = undefined;
    if (!videoId) return;
    let current = true;
    void loadSponsors(videoId).then((segments) => {
      if (current) sponsors = { videoId, segments };
    }).catch(() => {});
    return () => { current = false; };
  });

  function maintainPlayer(element: HTMLDivElement) {
    container = element;
    try {
      const v = localStorage.getItem("korero-watch-volume");
      if (v !== null && Number.isFinite(Number(v))) volume = Math.max(0, Math.min(1, Number(v)));
      muted = localStorage.getItem("korero-watch-muted") === "true";
    } catch { /* Storage can be unavailable. */ }
    clock.offset = detail.serverTime - Date.now();
    let active = true;
    let stopDesktopPointer: (() => void) | undefined;
    if (desktopApp()) void watchDesktop("korero:fullscreen-pointer", () => {
      if (active && youtube && document.fullscreenElement === stage) playerUi?.store.toggleControls(true);
    }).then((stop) => {
      if (active) stopDesktopPointer = stop;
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
      stopDesktopPointer?.();
    };
  }

  $effect(() => {
    generation;
    retry;
    const source = untrack(() => item?.source);
    return untrack(() => {
      sync = new PlaybackSync();
      appliedSeek = view.seekRevision;
      status = "loading";
      blocked = failed = false;
      seeking = pendingSeek = null;
      dragging = cancelledDrag = false;
      position = duration = 0;
      rates = [];
      if (!source) {
        if (document.fullscreenElement === stage) void document.exitFullscreen().catch(() => {});
        return;
      }
      let disposed = false;
      let updateScheduled = false;
      const player = attachPlayback(container, source, { title: label(item!) }, (state) => {
        if (state === "time") {
          position = adapter?.sample()?.position ?? position;
          return;
        }
        if (state !== "changed") {
          blocked = state === "blocked";
          failed = state === "error";
        }
        if (updateScheduled) return;
        updateScheduled = true;
        queueMicrotask(() => {
          updateScheduled = false;
          if (!disposed) update();
        });
      });
      adapter = player;
      adapter.volume(volume, muted);
      const disconnectUi = connectPlayerUi(container, player.media, {
        async play() {
          if (canControl && view.status !== "playing") await playback("play");
        },
        pause() {
          if (canControl && view.status === "playing") void playback("pause");
        },
        seek: requestSeek,
        rate(rate) {
          if (canControl && rates.includes(rate)) void playback("rate", { rate });
        },
        saveVolume,
        fullscreenError(failed) { fullscreenError = failed; },
        fullscreenTarget: stage,
      });
      return () => {
        disposed = true;
        adapter = undefined;
        disconnectUi();
        player.dispose();
      };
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

  $effect(() => {
    playerUi?.store.updateParty({
      paused: view.status !== "playing",
      ended: view.status === "ended",
      started: elapsed > 0 || view.status === "playing",
      waiting: status === "buffering",
      currentTime: elapsed,
      duration,
      seeking: pendingSeek !== null,
      playbackRate: view.rate,
      playbackRates: rates,
      playbackRateAvailability: rates.length > 1 ? "available" : "unavailable",
    });
  });

  $effect(() => {
    if (skin) updateSkin(skin, {
      canPlay: !!item && canControl,
      canSeek,
      keepControlsVisible: view.status !== "playing" || !!playerNotice,
    });
  });

  function trackControlActivity(element: HTMLElement) {
    const root = element.shadowRoot;
    const bar = root?.querySelector("media-controls-content");
    if (!bar) return;
    const listeners = new AbortController();
    const options = { signal: listeners.signal };
    let hovering = false;
    let release: (() => void) | undefined;

    const updateLock = () => {
      if (listeners.signal.aborted) return;
      const focus = root?.activeElement ?? document.activeElement;
      if (hovering || (bar.matches(":focus-within") && focus?.matches(":focus-visible"))) {
        release ??= playerUi?.store.requestControlsLock();
      } else {
        release?.();
        release = undefined;
      }
    };

    element.addEventListener("pointerenter", (event) => {
      if (event.pointerType !== "touch") playerUi?.store.toggleControls(true);
    }, options);
    bar.addEventListener("pointerenter", (event) => {
      if (!(event instanceof PointerEvent) || event.pointerType === "touch") return;
      hovering = true;
      updateLock();
    }, options);
    bar.addEventListener("pointerleave", () => {
      hovering = false;
      updateLock();
    }, options);
    bar.addEventListener("focusin", updateLock, options);
    bar.addEventListener("focusout", () => queueMicrotask(updateLock), options);
    return () => {
      listeners.abort();
      release?.();
    };
  }

  function saveVolume(next: number, mute: boolean) {
    volume = next;
    muted = mute;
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

  async function changeSponsorSetting(event: Event & { currentTarget: HTMLInputElement }) {
    const input = event.currentTarget;
    const enabled = input.checked;
    input.checked = !!view.skipSponsors;
    if (!canAdminister || savingSponsorSetting) return;
    savingSponsorSetting = true;
    try { await send({ type: "sponsorBlock", enabled }); }
    finally { savingSponsorSetting = false; }
  }

  function measureWorkspace(element: HTMLDivElement) {
    const observer = new ResizeObserver(([entry]) => { wide = (entry?.contentRect.width ?? 0) >= 768; });
    observer.observe(element);
    return () => observer.disconnect();
  }

  async function requestSeek(time: number) {
    if (!canSeek || cancelledDrag) return elapsed;
    if (dragging) seeking = time;
    else await commitSeek(time);
    return elapsed;
  }

  async function commitSeek(time: number) {
    if (!canSeek) return;
    const target = { position: time };
    pendingSeek = target;
    const result = await playback("seek", target);
    if (pendingSeek === target) {
      pendingSeek = result && result.revision > detail.stateRevision ? { ...target, stateRevision: result.revision } : null;
    }
  }

  function trackScrubbing(playerSkin: HTMLElement) {
    const slider = playerSkin.shadowRoot?.querySelector("media-time-slider");
    if (!slider) return;
    const listeners = new AbortController();
    const options = { signal: listeners.signal };
    slider.addEventListener("pointerdown", () => { cancelledDrag = false; }, options);
    slider.addEventListener("keydown", () => { cancelledDrag = false; }, options);
    slider.addEventListener("pointercancel", () => { cancelledDrag = true; }, options);
    slider.addEventListener("drag-start", () => { dragging = true; }, options);
    slider.addEventListener("drag-end", () => {
      dragging = false;
      const time = seeking;
      seeking = null;
      if (time !== null && !cancelledDrag) void commitSeek(time);
    }, options);
    return () => {
      dragging = cancelledDrag = false;
      listeners.abort();
    };
  }

  function resync() {
    blocked = false;
    if (failed) retry += 1;
    else update(true);
  }
</script>

<svelte:document onvisibilitychange={() => { if (!document.hidden) update(); }}
  onfullscreenchange={() => { if (document.fullscreenElement === stage) playerUi?.store.toggleControls(true); }} />

<div class="watch-workspace" {@attach measureWorkspace}>
  <watch-party-player class="watch-main" bind:this={playerUi}>
    {#if item}
      <header class="media-heading">
        <h3 class="truncate" title={label(item)}>{label(item)}</h3>
        <p class={["sync-status", { synced: !failed && status === "synced" }]} aria-live="polite">
          <span aria-hidden="true"></span>{$_(`activities.watch.status.${failed ? "error" : status}`)}
        </p>
      </header>
    {/if}
    <div class={["player-stage", { "embedded-player": youtube }]} role="region" aria-label={$_("activities.watch.media")} bind:this={stage}>
      <video-neutral-skin class={["watch-skin", { "embedded-player": youtube, "has-notice": playerNotice }]} bind:this={skin}
        {@attach prepareSkin} {@attach trackScrubbing} {@attach trackControlActivity}>
        <div class="screen">
          <div class="player" {@attach (element) => untrack(() => maintainPlayer(element))}></div>
          {#if !item}
            <div class="screen-message">
              <Film size={30} aria-hidden="true" />
              <p>{$_("activities.watch.empty")}</p>
            </div>
          {/if}
        </div>
        {#if item}
          <button class="player-button" type="button" slot="previous-video"
            title={$_("activities.watch.previous")} aria-label={$_("activities.watch.previous")}
            disabled={!canControl || index < 1} onclick={() => void playback("previous")}>
            <SkipBack size={17} aria-hidden="true" />
          </button>
          <button class="player-button" type="button" slot="next-video"
            title={$_("activities.watch.next")} aria-label={$_("activities.watch.next")}
            disabled={!canControl || index >= view.queue.length - 1} onclick={() => void playback("skip")}>
            <SkipForward size={17} aria-hidden="true" />
          </button>
          {@const recovery = failed ? "retry" : blocked ? "resumeLocal" : "resync"}
          <button class="player-button" type="button" slot="party-options" title={$_(`activities.watch.${recovery}`)}
            aria-label={$_(`activities.watch.${recovery}`)} onclick={resync}>
            {#if blocked}<Play size={17} aria-hidden="true" />{:else}<RefreshCw size={17} aria-hidden="true" />{/if}
          </button>
        {/if}
        {#if playerNotice}
          <p class="player-notice" slot="party-notice" role="alert">{$_(`activities.watch.${playerNotice}`)}</p>
        {/if}
      </video-neutral-skin>
    </div>
  </watch-party-player>

  <details class="queue" open={queueOpenByDefault}>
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
    {#if view.skipSponsors !== undefined && (canAdminister || view.skipSponsors)}
      <div class="sponsor-setting">
        <label>
          <input type="checkbox" checked={view.skipSponsors} disabled={!canAdminister || savingSponsorSetting} onchange={changeSponsorSetting} />
          {$_("activities.watch.skipSponsors")}
        </label>
        <a href="https://sponsor.ajay.app/" target="_blank" rel="noreferrer">SponsorBlock</a>
      </div>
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
  .watch-main { display: block; overflow: hidden; }
  .player-stage { container-type: inline-size; }
  .watch-skin {
    display: block; position: relative; width: 100%;
    height: max(12.5rem, 56.25cqi);
    --media-accent-color: var(--primary);
    --media-accent-text-color: var(--primary-foreground);
    --media-border-color: var(--border);
    --media-border-radius: var(--radius-md);
    --media-focus-ring-color: var(--ring);
    --media-font-family: inherit;
    --media-scale-unit: calc(14px * var(--text-scale));
    --media-controls-before-start: visible;
    --youtube-controls-height: calc(var(--media-scale-unit) * 5.25);
  }
  .watch-skin.embedded-player { height: calc(max(12.5rem, 56.25cqi) + var(--youtube-controls-height)); }
  .screen, .player { position: absolute; inset: 0; background: #111114; color: white; }
  .embedded-player .screen { bottom: var(--youtube-controls-height); }
  .player :global(video), .player :global(iframe) { width: 100%; height: 100%; border: 0; display: block; }
  .player :global(video) { object-fit: contain; }
  .screen-message {
    position: absolute; inset: 0; z-index: 40; display: grid; place-content: center; justify-items: center;
    gap: .7rem; padding: 1rem; text-align: center; background: #111114;
  }
  .screen-message :global(svg) { color: color-mix(in srgb, var(--primary) 70%, white); }
  .media-heading {
    display: flex; flex-wrap: wrap; align-items: baseline; justify-content: space-between;
    gap: .25rem .75rem; padding: .65rem clamp(.65rem, 2cqi, 1.15rem);
  }
  h3 { min-width: 0; font-weight: 650; }
  .sync-status { display: flex; align-items: baseline; gap: .4rem; color: var(--muted-foreground); font-size: var(--type-caption); }
  .sync-status span { flex: none; align-self: center; width: .42rem; height: .42rem; border-radius: 50%; background: currentColor; }
  .sync-status.synced { color: var(--success); }
  .player-button {
    display: inline-grid; flex: none; place-items: center;
    width: calc(var(--media-scale-unit) * 2.25); height: calc(var(--media-scale-unit) * 2.25);
    border-radius: var(--radius-sm); background: transparent; color: inherit; cursor: pointer;
  }
  .player-button:hover:not(:disabled) { background: var(--primary); color: var(--primary-foreground); }
  .player-button:focus-visible { outline: 2px solid var(--ring); outline-offset: -2px; }
  .player-button:disabled { opacity: .4; cursor: default; }
  .player-notice {
    position: absolute; z-index: 25; inset: .6rem .6rem auto; width: fit-content; max-width: calc(100% - 1.2rem);
    padding: .25rem .45rem; border-radius: var(--radius-sm); background: var(--card); color: var(--card-foreground);
    font-size: var(--type-caption);
  }
  .watch-skin.embedded-player.has-notice { --youtube-controls-height: calc(var(--media-scale-unit) * 5.25 + 3rem); }
  .embedded-player .player-notice { top: calc(100% - var(--youtube-controls-height) + .3rem); }
  .controls, form { display: flex; align-items: center; flex-wrap: wrap; gap: .35rem; }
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
  .sponsor-setting, .sponsor-setting label { display: flex; flex-wrap: wrap; align-items: center; gap: .4rem .6rem; }
  .sponsor-setting a { color: var(--muted-foreground); font-size: var(--type-caption); text-decoration: underline; }
  .queue li.current { background: var(--muted); }

  .player-stage:fullscreen { display: flex; flex-direction: column; background: black; }
  .player-stage:fullscreen .watch-skin { flex: 1; height: 0; --media-border-radius: 0; }
  @container activity (min-width: 48rem) { .watch-workspace { grid-template-columns: minmax(0, 1fr) minmax(15rem, 28%); } }
</style>
