<script lang="ts">
  import { untrack } from "svelte";
  import { _ } from "#lib/i18n";
  import { Button } from "#lib/components/ui/button/index.js";
  import type { ActivityDetail } from "#lib/connection/client";
  import type { GameModule } from "../catalog";
  import { ActivityBridge } from "./bridge";
  import { animating } from "./board";
  import { readBoardTheme, watchBoardTheme } from "./theme";

  let { detail, load, label, act, resync, announce }: {
    detail: ActivityDetail;
    load: () => Promise<GameModule>;
    label: string;
    act: (action: unknown, stateRevision: number) => Promise<number>;
    resync: () => Promise<void>;
    announce: (message: string) => void;
  } = $props();

  let status = $state<"loading" | "ready" | "failed">("loading");
  /** Bumped to rebuild the game after a failure, such as a lost graphics context. */
  let attempt = $state(0);
  let bridge: ActivityBridge | undefined;

  // New authoritative states go to the scene. Depending on the revision explicitly keeps the canvas in step
  // with the same update that re-renders the Svelte header, including actions made by the other player.
  $effect(() => {
    const next = detail;
    if (bridge && next.revision > bridge.detail.revision) bridge.push(next);
  });

  /** How long a still board keeps rendering before the loop sleeps until the next input or update. */
  const idleMs = 2500;

  function host(container: HTMLDivElement) {
    let disposed = false;
    let cleanup = () => {};
    status = "loading";
    void start(container, () => disposed).then((stop) => {
      if (disposed) stop();
      else cleanup = stop;
    }).catch((error: unknown) => {
      console.error("Activity board failed", error);
      if (!disposed) status = "failed";
    });
    return () => {
      disposed = true;
      cleanup();
      bridge = undefined;
    };
  }

  async function start(container: HTMLDivElement, disposed: () => boolean) {
    // Phaser, the game's scene and the audio engine load only when an activity is opened.
    const [Phaser, module, { gameAudio }] = await Promise.all([import("phaser"), load(), import("../audio/tone-backend")]);
    if (disposed()) return () => {};
    const sounds = gameAudio.createBus(module.sounds);
    const initial = untrack(() => detail);
    const activityBridge = new ActivityBridge(initial, {
      submit: (action, revision) => act(action, revision),
      resync, sounds, theme: readBoardTheme(), announce,
    });
    bridge = activityBridge;
    const stopTheme = watchBoardTheme((theme) => activityBridge.setTheme(theme));

    const ratio = () => Math.min(3, Math.max(1, window.devicePixelRatio || 1));
    let pixelRatio = ratio();
    const size = () => ({ width: Math.max(1, container.clientWidth), height: Math.max(1, container.clientHeight) });
    const { width, height } = size();
    const game = new Phaser.Game({
      type: Phaser.AUTO,
      parent: container,
      transparent: true,
      banner: false,
      autoFocus: false,
      disableContextMenu: true,
      // Game audio goes through the shared Tone.js service, never Phaser's sound manager.
      audio: { noAudio: true },
      fps: { target: 30, limit: 30 },
      input: { keyboard: false },
      render: { antialias: true, powerPreference: "low-power" },
      // Render at device resolution and scale the canvas back down, so boards stay crisp on high-density screens.
      scale: { mode: Phaser.Scale.NONE, width: width * pixelRatio, height: height * pixelRatio, zoom: 1 / pixelRatio },
      scene: [],
    });
    let lastActivity = performance.now();
    const wake = () => {
      lastActivity = performance.now();
      if (game.loop?.running === false && !document.hidden) game.loop.wake();
    };
    const stopUpdates = activityBridge.context().subscribe(wake);
    const stopThemeWake = activityBridge.context().onTheme(wake);
    const ready = new Promise<void>((resolve) => game.events.once(Phaser.Core.Events.READY, () => resolve()));
    await ready;
    if (disposed()) {
      activityBridge.dispose();
      stopUpdates();
      stopThemeWake();
      stopTheme();
      sounds.stopAll();
      sounds.dispose();
      game.destroy(true);
      return () => {};
    }
    game.scene.add("board", module.Scene, true, { context: activityBridge.context(), pixelRatio });
    game.canvas.setAttribute("aria-hidden", "true");
    game.events.on(Phaser.Core.Events.CONTEXT_LOST, () => { status = "failed"; });
    status = "ready";

    const resize = () => {
      const next = size();
      const nextRatio = ratio();
      if (nextRatio !== pixelRatio) {
        pixelRatio = nextRatio;
        game.registry.set("pixelRatio", pixelRatio);
        game.scale.setZoom(1 / pixelRatio);
      }
      game.scale.resize(Math.round(next.width * pixelRatio), Math.round(next.height * pixelRatio));
      wake();
    };
    game.registry.set("pixelRatio", pixelRatio);
    const observer = new ResizeObserver(resize);
    observer.observe(container);
    const windowListeners: Array<[EventTarget, string, EventListener]> = [];
    const addWindow = (target: EventTarget, type: string, listener: EventListener) => {
      target.addEventListener(type, listener, true);
      windowListeners.push([target, type, listener]);
    };
    addWindow(container, "pointerdown", () => { try { game.scale?.updateBounds?.(); } catch {} wake(); });
    addWindow(window, "scroll", () => { try { game.scale?.updateBounds?.(); } catch {} wake(); });
    addWindow(window, "resize", () => { try { game.scale?.updateBounds?.(); } catch {} resize(); });
    addWindow(window, "blur", () => { sounds.stopAll(); wake(); });

    // Background tabs and an idle board stop rendering; any input or new state wakes the loop.
    const visibility = () => {
      if (document.hidden) {
        sounds.stopAll();
        game.loop.sleep();
      } else wake();
    };
    document.addEventListener("visibilitychange", visibility);
    const unlock = () => gameAudio.unlock();
    const inputEvents = ["pointerdown", "pointermove", "wheel", "keydown"] as const;
    for (const type of inputEvents) container.addEventListener(type, wake, { capture: true, passive: true });
    container.addEventListener("pointerdown", unlock, { passive: true });
    const dpr = window.matchMedia(`(resolution: ${window.devicePixelRatio}dppx)`);
    const onDprChange = () => { resize(); dpr.addEventListener("change", onDprChange, { once: true }); };
    dpr.addEventListener("change", onDprChange, { once: true });
    const idle = setInterval(() => {
      const scene = game.scene.getScene("board");
      if (!game.loop.running || !scene) return;
      if (performance.now() - lastActivity > idleMs && !animating(scene) && !game.input.pointers.some((pointer) => pointer.isDown)) game.loop.sleep();
      else if (animating(scene)) lastActivity = performance.now();
    }, 500);

    return () => {
      clearInterval(idle);
      dpr.removeEventListener("change", onDprChange);
      observer.disconnect();
      for (const [target, type, listener] of windowListeners) target.removeEventListener(type, listener, true);
      document.removeEventListener("visibilitychange", visibility);
      for (const type of inputEvents) container.removeEventListener(type, wake, { capture: true });
      container.removeEventListener("pointerdown", unlock);
      stopUpdates();
      stopThemeWake();
      stopTheme();
      activityBridge.dispose();
      sounds.stopAll();
      sounds.dispose();
      // Destroying with `removeCanvas` frees the WebGL context and textures.
      game.destroy(true);
    };
  }
</script>

<div class="board-frame">
  {#key attempt}
    <div class="board-host" role="img" aria-label={label} {@attach host}></div>
  {/key}
  {#if status === "loading"}
    <p class="board-status" role="status">{$_("activities.board.loading")}</p>
  {:else if status === "failed"}
    <div class="board-status" role="alert">
      <p>{$_("activities.board.failed")}</p>
      <Button variant="outline" size="sm" onclick={() => { attempt++; }}>{$_("activities.board.retry")}</Button>
    </div>
  {/if}
</div>

<style>
  .board-frame { position: relative; flex: 1; min-width: 0; min-height: 0; display: flex; }
  .board-host { flex: 1; min-width: 0; min-height: 0; overflow: hidden; touch-action: none; user-select: none; cursor: pointer; }
  .board-host :global(canvas) { display: block; cursor: pointer; }
  .board-status {
    position: absolute;
    inset: 0;
    display: grid;
    place-content: center;
    justify-items: center;
    gap: .5rem;
    padding: 1rem;
    text-align: center;
    color: var(--muted-foreground);
    font-size: var(--type-small);
    pointer-events: none;
  }
  .board-status :global(button) { pointer-events: auto; }
</style>
