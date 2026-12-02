<script lang="ts">
  import { _ } from "#lib/i18n";
  import { CircleAlert, Eye, Gamepad2, LogOut, MessageCircle, Square, Users } from "@lucide/svelte";
  import IconButton from "#lib/components/IconButton.svelte";
  import Modal from "#lib/components/Modal.svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import { messageFrom } from "#lib/connection/client";
  import ActivityLobby from "./ActivityLobby.svelte";
  import ActivityResults from "./ActivityResults.svelte";
  import GameVolumeControl from "./GameVolumeControl.svelte";
  import { gameAudio } from "./audio/unlock";
  import { activityTurn, gameClient } from "./catalog";
  import { gameName } from "./labels";
  import PhaserGameHost from "./phaser/PhaserGameHost.svelte";
  import { getActivities } from "./state.svelte";
  import confetti from "@hiseb/confetti";

  const activities = getActivities();
  const scope = $derived(activities.scope);
  const detail = $derived(activities.detail);
  const summary = $derived(activities.channelActivity);
  const gameId = $derived(detail?.gameId ?? summary?.gameId ?? "");
  const game = $derived(activities.games.find(({ id }) => id === gameId));
  const client = $derived(gameClient(gameId));
  const name = $derived(gameName(gameId, game?.name));
  const playable = $derived(detail ? activities.playable(detail.gameId, detail.gameVersion) : true);
  const lateJoin = $derived(summary?.lateJoin ?? game?.capabilities?.lateJoin ?? false);
  const social = $derived((summary?.competitive ?? game?.capabilities?.competitive) === false);
  const canJoin = $derived(Boolean(summary && (summary.phase === "lobby" || (summary.phase === "playing" && lateJoin)) &&
    scope?.channel.canJoinActivities && summary.players.length < summary.maxPlayers));
  const turn = $derived(activityTurn(detail));
  const turnName = $derived(turn === null ? "" : detail?.players[turn]?.displayName ?? "");
  const activePlayers = $derived(detail?.players.filter(({ left }) => !left) ?? summary?.players ?? []);
  const spectatorCount = $derived(detail?.spectatorCount ?? summary?.spectatorCount ?? 0);
  let confirmEnd = $state(false);
  let acting = $state(false);
  let announcement = $state("");
  let resultOverlay = $state("");
  let confettiRevision = $state<number | null>(null);
  let autoJoinAttempted = $state<string | null>(null);
  let autoStartAttempted = $state<string | null>(null);
  $effect(() => {
    const id = summary?.id ?? null;
    if (social || detail || !id || autoJoinAttempted === id || activities.busy) return;
    autoJoinAttempted = id;
    const s = summary!;
    if (!activities.supportsRenderer(s.gameId)) return;
    const canSpectate = scope?.channel.canSpectateActivities === true;
    if (canJoin) void activities.join(id, "player");
    else if (canSpectate) void activities.join(id, "spectator");
  });
  $effect(() => {
    const id = detail?.id ?? null;
    if (!detail || !detail.permissions.start || activities.busy || autoStartAttempted === id) return;
    autoStartAttempted = id;
    void activities.start();
  });

  async function act(action: unknown) {
    if (acting) return false;
    acting = true;
    activities.error = "";
    gameAudio.unlock();
    try {
      await activities.act(action);
      return true;
    } catch (error) {
      activities.error = messageFrom(error);
      await activities.resync().catch(() => {});
      return false;
    } finally {
      acting = false;
    }
  }

  function status() {
    if (!detail) return $_(`activities.phase.${summary?.phase ?? "lobby"}`);
    if (detail.phase === "playing" && turn !== null) return turn === detail.you.seat ? $_("activities.header.yourTurn") : $_("activities.header.theirTurn", { name: turnName });
    return $_(`activities.phase.${detail.phase}`);
  }

  // Announce the outcome to assistive technology, then return to the lobby after a brief pause.
  $effect(() => {
    const result = detail?.result;
    if (!result || detail?.phase !== "finished") {
      announcement = "";
      resultOverlay = "";
      return;
    }
    const winners = result.winners.map((seat) => detail!.players[seat]?.displayName ?? "").filter(Boolean);
    const message = result.draw
      ? $_("activities.results.draw")
      : detail!.you.seat !== null && result.winners.includes(detail!.you.seat)
        ? $_("activities.results.youWon")
        : $_("activities.results.won", { name: winners.join(", ") });
    announcement = message;
    const announceTimer = setTimeout(() => { announcement = ""; }, 3000);

    const youWon = detail!.you.seat !== null && result.winners.includes(detail!.you.seat);
    const youLost = !result.draw && detail!.you.seat !== null && !result.winners.includes(detail!.you.seat);
    let overlayTimer: ReturnType<typeof setTimeout> | undefined;
    if (!result.draw && (youWon || youLost)) {
      resultOverlay = youWon ? "YOU WIN" : "YOU LOSE";
      overlayTimer = setTimeout(() => { resultOverlay = ""; }, 2500);
      if (youWon && confettiRevision !== detail!.revision) {
        confettiRevision = detail!.revision;
        const style = getComputedStyle(document.documentElement);
        const colors = [style.getPropertyValue("--primary"), style.getPropertyValue("--accent"), style.getPropertyValue("--success")]
          .map((value) => value.trim()).filter(Boolean);
        confetti({ count: 140, size: 1.1, velocity: 220, color: colors.length ? colors : undefined });
        // Keep confetti behind the overlay text.
        setTimeout(() => {
          document.querySelectorAll("canvas").forEach((canvas) => {
            if (canvas.style.zIndex === "999999999") canvas.style.zIndex = "10";
          });
        }, 0);
      }
    }

    let rematchTimer: ReturnType<typeof setTimeout> | undefined;
    const canRematch = Boolean(detail.permissions.rematch) &&
      activities.scope?.snapshot.account.id === detail.organiserId;
    if (canRematch) {
      rematchTimer = setTimeout(() => { void activities.rematch(); }, 3000);
    }
    return () => {
      clearTimeout(announceTimer);
      if (overlayTimer) clearTimeout(overlayTimer);
      if (rematchTimer) clearTimeout(rematchTimer);
    };
  });
</script>

<header class="workspace-header activity-header">
  <div class="heading-icon">{#if client}<client.icon size={19} aria-hidden="true" />{:else}<Gamepad2 size={19} aria-hidden="true" />{/if}</div>
  <div class="flex-content">
    <div class="breadcrumb truncate">{$_("activities.header.inChannel", { channel: scope?.channel.name ?? "" })}</div>
    <h2 class="truncate">{name}</h2>
    <p class="activity-status truncate">
      <span class={["phase", { turn: detail && turn === detail.you.seat && turn !== null }]}>{status()}</span>
      <span><Users size={13} aria-hidden="true" /> {activePlayers.map(({ displayName }) => displayName).join(" · ")}</span>
      {#if spectatorCount}<span title={detail?.spectators.map(({ displayName }) => displayName).join(", ")}><Eye size={13} aria-hidden="true" /> {$_("activities.header.spectators", { count: spectatorCount })}</span>{/if}
    </p>
  </div>
  {#if game?.capabilities?.audio !== false}<GameVolumeControl />{/if}
  <IconButton label={$_("activities.header.backToChat")} onclick={() => activities.backToChat()}><MessageCircle size={18} aria-hidden="true" /></IconButton>
  {#if detail?.permissions.end}
    <IconButton label={$_("activities.header.end")} disabled={Boolean(activities.busy)} onclick={() => { if (social) confirmEnd = true; else void activities.end(); }}>
      <Square size={16} aria-hidden="true" />
    </IconButton>
  {/if}
  {#if detail}
    <IconButton label={$_("activities.header.leave")} disabled={Boolean(activities.busy)} onclick={() => void activities.leave()}>
      <LogOut size={18} aria-hidden="true" />
    </IconButton>
  {/if}
</header>

<div class="activity-body">
  {#if activities.error}
    <div class="notice" role="alert"><CircleAlert size={17} aria-hidden="true" /><span>{activities.error}</span></div>
  {/if}
  {#if !detail}
    <section class="join-prompt">
      {#if activities.busy}
        <p class="field-hint">{$_("activities.browser.starting")}</p>
      {:else if activities.error}
        <p class="notice" role="alert">{activities.error}</p>
      {:else}
        <p>{$_("activities.lobby.notJoined", { game: name })}</p>
        {#if summary?.phase !== "lobby"}<p class="field-hint">{$_("activities.lobby.inProgress")}</p>{/if}
      {/if}
      {#if summary && activities.supportsRenderer(summary.gameId)}
        <div class="actions">
          {#if canJoin && social}
            <Button disabled={Boolean(activities.busy)} onclick={() => void activities.join(summary.id, "player")}>
              {$_("activities.joinSocial")}
            </Button>
          {/if}
          {#if scope?.channel.canSpectateActivities && (social || !canJoin)}
            <Button variant="outline" disabled={Boolean(activities.busy)} onclick={() => {
              if (!social) gameAudio.unlock();
              void activities.join(summary.id, "spectator");
            }}><Eye size={16} aria-hidden="true" /> {$_("activities.lobby.watch")}</Button>
          {/if}
        </div>
      {/if}
    </section>
  {:else if detail.phase === "lobby"}
    <ActivityLobby {detail} {game} />
  {:else if !playable || !client}
    <p class="notice" role="status">{$_("activities.browser.notAvailable")}</p>
  {:else if client.renderer === "svelte"}
    {#key detail.id}
      {@const id = detail.id}
      {#await client.load()}
        <p role="status">{$_("activities.browser.starting")}</p>
      {:then renderer}
        <renderer.default {detail} accountId={scope?.snapshot.account.id ?? ""} signals={scope?.view.activitySignals ?? []}
          act={(action) => activities.rendererRequest(id, "activity.action", { action, revision: detail?.stateRevision ?? 0 })}
          read={(offset = 0, revision) => activities.rendererRequest(id, "activity.data.get", { offset, revision })}
          signal={(signal) => activities.rendererRequest(id, "activity.signal", { signal })}
          sampleClock={() => activities.sampleClock(id)} />
      {:catch}
        <p class="notice" role="alert">{$_("activities.browser.notAvailable")}</p>
      {/await}
    {/key}
  {:else}
    <ActivityResults {detail} />
    <div class="game-area">
      <!-- A different activity always gets a fresh board. -->
      {#key detail.id + "/" + detail.games}
        <PhaserGameHost {detail} load={client.load} label={$_("activities.board.label", { game: name })}
          act={(action, revision) => activities.act(action, revision)} resync={() => activities.resync()}
          announce={(message) => { announcement = message; }} />
      {/key}
      {#if client.controls}
        <aside class="game-panel">
          {#await client.controls() then controls}
            <controls.default {detail} {act} busy={acting} />
          {/await}
        </aside>
      {/if}
    </div>
  {/if}
  {#if resultOverlay}
    <div class="win-overlay" role="status" aria-live="assertive">
      <span class={["win-text", { lose: resultOverlay === "YOU LOSE" }]}>{resultOverlay}</span>
    </div>
  {/if}
  <p class="sr-only" aria-live="polite">{announcement}</p>
</div>

<Modal bind:open={activities.confirmLeave} title={$_("activities.leave.title")} description={$_("activities.leave.description")}
  dismissible={!activities.busy}>
  {#snippet icon()}<LogOut size={21} />{/snippet}
  <div class="dialog-actions">
    <Button variant="outline" onclick={() => { activities.confirmLeave = false; }}>{$_("activities.leave.stay")}</Button>
    <Button variant="destructive" disabled={Boolean(activities.busy)} onclick={() => void activities.leave(true)}>{$_("activities.leave.confirm")}</Button>
  </div>
</Modal>

<Modal bind:open={confirmEnd} title={$_("activities.header.end")} description={$_("activities.confirmEnd")} dismissible={!activities.busy}>
  <Button variant="destructive" disabled={Boolean(activities.busy)} onclick={() => { confirmEnd = false; void activities.end(); }}>
    {$_("activities.header.end")}
  </Button>
</Modal>

<style>
  .activity-status {
    display: flex;
    flex-wrap: wrap;
    gap: .125rem .75rem;
    color: var(--muted-foreground);
    font-size: var(--type-caption);
  }
  .activity-status span { display: inline-flex; align-items: center; gap: .25rem; }
  .phase.turn { color: var(--primary); font-weight: 700; }
  .activity-body {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: .75rem;
    min-height: 0;
    padding: var(--ui-gap);
    padding-bottom: max(var(--ui-gap), var(--safe-area-inset-bottom));
    overflow: auto;
    container: activity / inline-size;
    position: relative;
  }
  .win-overlay {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    pointer-events: none;
    z-index: 20;
    background: color-mix(in srgb, var(--background) 35%, transparent);
    animation: win-fade .25s ease-out;
  }
  .win-text {
    font-size: clamp(2.5rem, 12cqi, 6rem);
    font-weight: 900;
    letter-spacing: .05em;
    color: var(--success);
    text-shadow: 0 4px 24px color-mix(in srgb, var(--success) 45%, transparent);
    animation: win-pop .4s cubic-bezier(.2, .9, .3, 1.4);
  }
  .win-text.lose { color: var(--destructive, #ef4444); text-shadow: 0 4px 24px color-mix(in srgb, var(--destructive, #ef4444) 45%, transparent); }
  @keyframes win-fade { from { opacity: 0; } to { opacity: 1; } }
  @keyframes win-pop { from { transform: scale(.6); opacity: 0; } to { transform: scale(1); opacity: 1; } }
  .join-prompt { display: grid; gap: .75rem; width: min(100%, 34rem); margin: auto; text-align: center; }
  .actions { display: flex; flex-wrap: wrap; justify-content: center; gap: .5rem; }
  .game-area { display: flex; flex: 1; flex-direction: column; gap: .75rem; min-height: 0; }
  .game-area > :global(.board-frame) { min-height: min(100cqi, 60vh); }
  .game-panel {
    display: grid;
    align-content: start;
    gap: .75rem;
    min-width: 0;
    height: 18rem;
    max-height: 18rem;
    overflow: auto;
    flex: 0 0 auto;
    padding-top: .75rem;
    border-top: 1px solid var(--border);
  }
  .game-panel :global(.game-side) { display: grid; gap: .625rem; }
</style>
