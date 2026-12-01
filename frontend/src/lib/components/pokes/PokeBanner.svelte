<script lang="ts">
  import Tooltip from "#lib/components/Tooltip.svelte";
  import { BellOff, BellRing, Check, CircleAlert, ExternalLink, MessageCircle, PhoneIncoming, X } from "@lucide/svelte";
  import Modal from "#lib/components/Modal.svelte";
  import LinkedText from "#lib/components/chat/LinkedText.svelte";
  import IconButton from "#lib/components/IconButton.svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import type { IncomingPoke, PokeCenter } from "#lib/pokes/pokes.svelte";
  import { _ } from "#lib/i18n";

  let { pokes, showServer, serverName, channelFor, canPokeBack, onreply, onpokeback, onjoin }: {
    pokes: PokeCenter;
    /** Name the server on each poke when several are connected. */
    showServer: boolean;
    serverName: (origin: string) => string;
    /** The voice channel the sender is in, when the user could join them there. */
    channelFor: (poke: IncomingPoke) => { name: string } | undefined;
    canPokeBack: (poke: IncomingPoke) => boolean;
    onreply: (poke: IncomingPoke) => void;
    onpokeback: (poke: IncomingPoke) => void;
    onjoin: (poke: IncomingPoke) => void;
  } = $props();

  const latest = $derived(pokes.incoming.at(-1));
  /** A link from a poke message waiting for the user to confirm it. */
  let externalUrl = $state("");

  function openLink() {
    window.open(externalUrl, "_blank", "noopener,noreferrer");
    externalUrl = "";
  }
</script>

<div class="sr-only" role="status">
  {#if latest}{$_("pokes.pokedYou", { name: latest.senderName, count: latest.count })}. {latest.message}{/if}
</div>

{#if pokes.incoming.length}
  <ol class="fixed inset-x-3 top-[max(0.75rem,var(--safe-area-inset-top))] z-50 mx-auto grid max-w-md gap-2" aria-label={$_("pokes.banner.label")}>
    {#each [...pokes.incoming].reverse() as poke (poke.key)}
      {@const channel = channelFor(poke)}
      <!-- Hovering or focusing a poke pauses its auto-dismiss countdown. -->
      <li class="poke-card flex items-start gap-3 rounded-lg border bg-popover p-3 text-popover-foreground shadow-lg"
        onpointerenter={() => pokes.hold(poke.key, true)} onpointerleave={() => pokes.hold(poke.key, false)}
        onfocusin={() => pokes.hold(poke.key, true)} onfocusout={() => pokes.hold(poke.key, false)}>
        <BellRing size={20} class="poke-bell mt-0.5 shrink-0 text-(--info)" aria-hidden="true" />
        <div class="min-w-0 flex-1 wrap-anywhere">
          <p class="flex items-center gap-1.5 text-sm">
            <!-- The count shows as a badge, so the heading always uses the single-poke wording. -->
            <strong>{$_("pokes.pokedYou", { name: poke.senderName, count: 1 })}</strong>
            {#if poke.count > 1}
              <span class="rounded-full bg-muted px-1.5 text-xs tabular-nums text-muted-foreground" aria-label={$_("pokes.banner.times", { count: poke.count })}>×{poke.count}</span>
            {/if}
          </p>
          {#if showServer}<p class="text-xs text-muted-foreground">{serverName(poke.origin)}</p>{/if}
          {#if poke.message}<p class="mt-0.5 text-sm"><LinkedText text={poke.message} onlink={(url) => { externalUrl = url; }} /></p>{/if}
          <div class="mt-2 flex flex-wrap gap-1.5">
            <Button size="sm" onclick={() => onreply(poke)}><MessageCircle aria-hidden="true" /> {$_("pokes.banner.reply")}</Button>
            {#if canPokeBack(poke)}
              {@const wait = pokes.cooldown(poke.origin)}
              <Tooltip text={wait ? $_("pokes.banner.tryAgainIn", { seconds: wait }) : undefined}>{#snippet child({ props })}
                <Button {...props} size="sm" variant="outline" disabled={wait > 0 || pokes.isSending({ origin: poke.origin, accountId: poke.senderId })}
                  onclick={() => onpokeback(poke)}>
                  <BellRing aria-hidden="true" /> {wait ? $_("pokes.banner.pokeBackWait", { seconds: wait }) : $_("pokes.banner.pokeBack")}
                </Button>
              {/snippet}</Tooltip>
            {/if}
            {#if channel}
              <Button size="sm" variant="outline" onclick={() => onjoin(poke)}><PhoneIncoming aria-hidden="true" /> {$_("pokes.banner.join", { channel: channel.name })}</Button>
            {/if}
            {#if poke.serverId}
              <Tooltip text={$_("pokes.banner.muteHint", { name: poke.senderName })}>{#snippet child({ props })}
                <Button {...props} size="sm" variant="ghost"
                  onclick={() => pokes.mute(poke.serverId, poke.senderId, poke.senderName)}>
                  <BellOff aria-hidden="true" /> {$_("pokes.banner.mute")}
                </Button>
              {/snippet}</Tooltip>
            {/if}
          </div>
        </div>
        <IconButton label={$_("pokes.banner.dismiss", { name: poke.senderName })} onclick={() => pokes.dismiss(poke.key)}><X size={16} aria-hidden="true" /></IconButton>
      </li>
    {/each}
  </ol>
{/if}

<Modal bind:open={() => Boolean(externalUrl), (open) => { if (!open) externalUrl = ""; }} title={$_("dm.conversation.externalTitle")}
  description={$_("dm.conversation.externalDescription")}>
  {#snippet icon()}<ExternalLink size={20} aria-hidden="true" />{/snippet}
  <div class="key-display mb-3"><code dir="ltr">{externalUrl}</code></div>
  <div class="dialog-actions">
    <Button variant="outline" onclick={() => { externalUrl = ""; }}>{$_("common.cancel")}</Button>
    <Button onclick={openLink}>{$_("dm.conversation.openInBrowser")}</Button>
  </div>
</Modal>

{#if pokes.status}
  {#key pokes.status.id}
    <div class="poke-status fixed inset-x-3 bottom-[max(5rem,calc(var(--safe-area-inset-bottom)+5rem))] z-50 mx-auto flex w-fit max-w-md items-center gap-2 rounded-lg border bg-popover px-3 py-2 text-sm text-popover-foreground shadow-lg"
      role={pokes.status.kind === "error" ? "alert" : "status"}>
      {#if pokes.status.kind === "sent"}
        <Check size={16} class="shrink-0 text-(--success)" aria-hidden="true" />
      {:else}
        <CircleAlert size={16} class="shrink-0 text-destructive" aria-hidden="true" />
      {/if}
      <span class="wrap-anywhere">{pokes.status.text}</span>
    </div>
  {/key}
{/if}

<style>
  /* Banners overlap the desktop title bar, whose drag region would otherwise swallow their clicks. */
  .poke-card, .poke-status { -webkit-app-region: no-drag; }
  .poke-card { animation: poke-in 180ms ease-out; }
  .poke-status { animation: poke-in 160ms ease-out; }
  .poke-card :global(.poke-bell) { animation: poke-ring 600ms ease-in-out 1; transform-origin: 50% 10%; }
  @keyframes poke-in { from { opacity: 0; transform: translateY(-6px); } }
  @keyframes poke-ring {
    20% { transform: rotate(14deg); }
    40% { transform: rotate(-12deg); }
    60% { transform: rotate(8deg); }
    80% { transform: rotate(-4deg); }
  }
  @media (prefers-reduced-motion: reduce) {
    .poke-card, .poke-status, .poke-card :global(.poke-bell) { animation: none; }
  }
</style>
