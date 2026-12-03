<script lang="ts">
  import { ArrowUpRight, Check, ChevronDown, Server } from "@lucide/svelte";
  import { contactSession, peerOnline, type contactDelivery, type ContactRoute } from "#lib/chat/contact-routes";
  import * as Popover from "#lib/components/ui/popover/index.js";
  import { _ } from "#lib/i18n";
  import { getWorkspace } from "#lib/workspace";

  type Delivery = ReturnType<typeof contactDelivery>[number];
  let { routes, delivery, labels }: { routes: ContactRoute[]; delivery: Delivery[]; labels: ReadonlyMap<string, string> } = $props();
  const workspace = getWorkspace();
  const destination = $derived(delivery[0]);
  const destinationName = $derived(destination ? labels.get(destination.route.origin) : undefined);
  let open = $state(false);
  const entries = $derived(routes.map((route) => {
    const session = contactSession(route, workspace.contactSessions);
    const candidate = delivery.find((possible) => possible.route.key === route.key);
    const selected = candidate !== undefined && candidate === destination;
    const status = selected ? (candidate.online ? "currentOnline" : "currentQueue")
      : candidate ? (candidate.online ? "available" : "canQueue")
      : !session ? "disconnected"
      : peerOnline(session, route.peerId) && !workspace.contactProofCurrent(route, session) ? "checkingIdentity"
      : "unavailable";
    return { route, server: labels.get(route.origin) ?? route.origin, session, selected, status };
  }).sort((a, b) => Number(b.selected) - Number(a.selected) || a.server.localeCompare(b.server)));
</script>

<Popover.Root bind:open>
  <Popover.Trigger aria-label={destinationName
    ? $_("dm.contacts.routeMenuFor", { server: destinationName }) : $_("dm.contacts.routeMenu")}>
    {#snippet child({ props })}
      <button {...props} type="button" class="route-trigger">
        <Server size={16} aria-hidden="true" />
        <span class="route-trigger-text">
          <span class="route-caption">{$_("dm.contacts.deliveryRoute")}</span>
          <strong class="truncate">{destinationName ?? $_("dm.contacts.noRoute")}</strong>
        </span>
        <ChevronDown size={14} aria-hidden="true" />
      </button>
    {/snippet}
  </Popover.Trigger>
  <Popover.Content side="bottom" align="end" sideOffset={8} class="max-w-[calc(100vw-1.5rem)]" aria-label={$_("dm.contacts.routeMenu")}>
    <div class="route-heading">
      <strong>{$_("dm.contacts.routeMenu")}</strong>
      <span>{$_("dm.contacts.automaticRoute")}</span>
    </div>
    <ul class="route-list">
      {#each entries as { route, server, session, selected, status } (route.key)}
        <li data-selected={selected || undefined}>
          <button type="button" class="route-entry" disabled={!session} aria-label={$_("dm.contacts.openRoute", { server })}
            aria-describedby={`delivery-status-${route.serverId}-${route.peerId}-${route.origin}`}
            onclick={() => { open = false; workspace.showServerDirectMessages(route.origin, route.peerId); }}>
            <Server size={16} class={selected ? "text-primary" : "text-muted-foreground"} aria-hidden="true" />
            <span class="route-entry-text"><strong class="truncate">{server}</strong>
              <small id={`delivery-status-${route.serverId}-${route.peerId}-${route.origin}`}>{$_(`dm.contacts.routeStatus.${status}`)}</small>
            </span>
            {#if selected}<Check size={15} class="text-primary" aria-hidden="true" />
            {:else if session}<ArrowUpRight size={13} class="text-muted-foreground" aria-hidden="true" />{/if}
          </button>
        </li>
      {/each}
    </ul>
  </Popover.Content>
</Popover.Root>

<style>
  .route-trigger, .route-entry { display: flex; align-items: center; gap: .5rem; min-width: 0; padding: .375rem .5rem; border-radius: var(--radius-sm); text-align: start; }
  .route-trigger { max-width: min(14rem, 50%); border: 1px solid var(--border); }
  .route-trigger:hover, .route-entry:hover:enabled { background: var(--control-hover); }
  .route-trigger :global(svg), .route-entry :global(svg) { flex: none; }
  .route-trigger-text, .route-entry-text { display: grid; min-width: 0; flex: 1; line-height: 1.25; }
  .route-trigger-text strong { font-size: var(--type-small); }
  .route-caption, small { color: var(--muted-foreground); font-size: .7rem; }
  .route-heading { display: grid; gap: .125rem; padding: .125rem .375rem .5rem; border-bottom: 1px solid var(--border); }
  .route-heading span { color: var(--muted-foreground); font-size: var(--type-small); }
  .route-list { display: grid; gap: .25rem; max-height: min(18rem, 46dvh); overflow-y: auto; }
  .route-entry { width: 100%; }
  .route-entry:disabled { opacity: .68; }
  [data-selected] { border-radius: var(--radius-sm); background: color-mix(in srgb, var(--primary) 14%, transparent); }
</style>
