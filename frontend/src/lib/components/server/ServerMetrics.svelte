<script lang="ts">
  import Tooltip from "#lib/components/Tooltip.svelte";
  import { _, locale } from "#lib/i18n";
  import { timeOptions } from "#lib/time-format";
  import { onMount } from "svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import { apiFor, messageFrom, requestError } from "#lib/connection/client";
  import { formatBitrate, formatBytes, usageLevel } from "#lib/metrics-format";

  let { origin }: { origin: string } = $props();
  type Metrics = Extract<Awaited<ReturnType<ReturnType<typeof apiFor>["admin"]["metrics"]["get"]>>["data"], { storage: unknown }>;
  const refreshMs = 5000;

  let metrics = $state.raw<Metrics | null>(null);
  let loading = false;
  let error = $state("");
  const formatTime = $derived(new Intl.DateTimeFormat($locale, { timeStyle: "medium", ...$timeOptions }));

  onMount(() => {
    void load();
    const timer = setInterval(() => { if (!document.hidden) void load(); }, refreshMs);
    return () => clearInterval(timer);
  });

  async function load() {
    if (loading) return;
    loading = true;
    try {
      const response = await apiFor(origin).admin.metrics.get();
      if (response.error) throw requestError(response.error);
      if (!response.data || !("storage" in response.data)) throw requestError({ value: response.data });
      metrics = response.data;
      error = "";
    } catch (reason) {
      error = messageFrom(reason);
    } finally {
      loading = false;
    }
  }

  const percent = (used: number, limit: number) => limit > 0 ? Math.min(100, (used / limit) * 100) : 0;
  const shownPercent = (used: number, limit: number) => {
    const value = limit > 0 ? (used / limit) * 100 : 0;
    return value > 0 && value < 1 ? "<1%" : `${Math.round(value)}%`;
  };

  let budgets = $derived.by(() => {
    if (!metrics) return [];
    const { messages, attachments, hostedAccounts, customEmojis } = metrics.storage;
    return [
      { label: $_("metrics.messages"), hint: $_("metrics.messagesHint"), ...messages },
      ...(attachments.enabled ? [{ label: $_("metrics.attachments"), hint: $_("metrics.attachmentsHint"), ...attachments }] : []),
      ...(hostedAccounts.registration === "open" || hostedAccounts.accounts > 0 ? [{
        label: $_("metrics.hostedAccounts"), hint: $_("metrics.accountsOf", { used: hostedAccounts.accounts.toLocaleString($locale), limit: hostedAccounts.accountLimit.toLocaleString($locale) }),
        used: hostedAccounts.used, limit: hostedAccounts.limit,
      }] : []),
      ...(customEmojis ? [{
        label: $_("metrics.customEmojis"), hint: $_("metrics.customEmojisOf", { used: customEmojis.count.toLocaleString($locale), limit: customEmojis.countLimit.toLocaleString($locale) }),
        used: customEmojis.used, limit: customEmojis.limit,
      }] : []),
    ];
  });
</script>

{#snippet meter(label: string, hint: string, used: number, limit: number, format: (value: number) => string)}
  {@const level = usageLevel(used, limit)}
  <div class="meter-row">
    <div class="meter-heading">
      <div class="meter-label">
        <strong>{label}</strong>
        <span class="field-hint">{hint}{#if level === "critical"} · <span class="meter-alert">{$_("metrics.nearlyFull")}</span>{/if}</span>
      </div>
      <span class="meter-value"><strong>{format(used)}</strong>
        <span class="field-hint">{$_("metrics.ofLimit", { limit: format(limit) })}</span>
        <span class="meter-percent" data-level={level}>{shownPercent(used, limit)}</span></span>
    </div>
    <div class="meter" data-level={level} role="meter" aria-label={label} aria-valuemin={0} aria-valuemax={limit}
      aria-valuenow={Math.min(used, limit)} aria-valuetext={$_("metrics.usedOf", { used: format(used), limit: format(limit) })}>
      {#if used > 0}<div class="meter-fill" style:width={`max(4px, ${percent(used, limit)}%)`}></div>{/if}
    </div>
  </div>
{/snippet}

{#snippet heading(title: string, hint: string)}
  <div class="panel-heading"><div><h3>{title}</h3><p class="field-hint">{hint}</p></div></div>
{/snippet}

<section aria-label={$_("metrics.label")} class="server-metrics" aria-busy={!metrics && !error}>
  <div class="metrics-toolbar">
    <p class="field-hint" role="status">
      {#if metrics}{$_("metrics.updated", { time: formatTime.format(metrics.sampledAt), seconds: refreshMs / 1000 })}{:else if !error}{$_("metrics.loading")}{/if}
    </p>
    <Button variant="outline" onclick={load}>{$_("common.refresh")}</Button>
  </div>
  {#if error}<p class="form-error" role="alert">{error}</p>{/if}

  {#if metrics}
    {@const { connections, bandwidth, storage } = metrics}
    <div class="metrics-grid">
      <section class="admin-panel">
        {@render heading($_("metrics.connectedUsers"), $_("metrics.connectedUsersHint"))}
        <dl class="stat-tiles">
          <div><dt>{$_("metrics.usersOnline")}</dt><dd>{connections.users.toLocaleString($locale)}</dd></div>
          <div><dt>{$_("metrics.connections")}</dt><dd>{connections.connections.toLocaleString($locale)}</dd></div>
          <div><dt>{$_("metrics.voiceChannels")}</dt><dd>{connections.voiceChannels.toLocaleString($locale)}</dd></div>
        </dl>
        {@render meter($_("metrics.capacity"), "server.max_users", connections.connections, connections.maxUsers,
          (value) => value.toLocaleString($locale))}
      </section>

      <section class="admin-panel">
        {@render heading($_("metrics.bandwidth"), $_("metrics.bandwidthHint"))}
        <dl class="stat-tiles">
          <div><dt>{$_("metrics.inbound")}</dt><dd>{formatBitrate(bandwidth.inboundBitrate)}</dd></div>
          <div><dt>{$_("metrics.outbound")}</dt><dd>{formatBitrate(bandwidth.outboundBitrate)}</dd></div>
          <div><dt>{$_("metrics.transports")}</dt><dd>{bandwidth.transports.toLocaleString($locale)}</dd></div>
        </dl>
        {@render meter($_("metrics.outboundCapacity"), "media.max_rtp_egress_bitrate", bandwidth.outboundBitrate, bandwidth.egressLimit,
          formatBitrate)}
      </section>
    </div>

    <section class="admin-panel">
      <div class="panel-heading">
        <div><h3>{$_("metrics.storage")}</h3><p class="field-hint">{$_("metrics.storageHint")}</p></div>
        <Tooltip text={$_("metrics.databaseHint")}>{#snippet child({ props })}
          <span {...props} class="panel-count">{$_("metrics.database", { size: formatBytes(storage.database.bytes) })}</span>
        {/snippet}</Tooltip>
      </div>
      <div class="meter-list">
        {#each budgets as budget (budget.label)}
          {@render meter(budget.label, budget.hint, budget.used, budget.limit, formatBytes)}
        {/each}
      </div>
      {#if !storage.attachments.enabled}
        <p class="field-hint">{$_("metrics.attachmentsOff")}</p>
      {/if}
    </section>
  {/if}
</section>

<style>
  .server-metrics { display: grid; gap: var(--ui-gap); }
  .metrics-toolbar { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: .5rem 1rem; }
  .metrics-toolbar p { margin: 0; }
  .metrics-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 22rem), 1fr)); gap: var(--ui-gap); }
  .admin-panel { display: grid; align-content: start; gap: 1rem; padding: var(--ui-gap); border: 1px solid var(--border);
    border-radius: var(--radius-lg); background: var(--card); }
  .admin-panel > p { margin: 0; }
  .panel-heading { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: .75rem 1rem; }
  .panel-heading h3 { margin: .2rem 0; }
  .panel-heading p { margin: 0; }
  .panel-count { height: 2rem; padding-inline: .6rem; display: grid; place-items: center; border-radius: var(--radius-md);
    background: var(--muted); color: var(--muted-foreground); font-variant-numeric: tabular-nums; white-space: nowrap; }
  .stat-tiles { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: .5rem; margin: 0; }
  .stat-tiles div { min-width: 0; padding: .6rem .75rem; border-radius: var(--radius-md); background: var(--muted); }
  .stat-tiles dt { color: var(--muted-foreground); font-size: .8rem; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .stat-tiles dd { margin: .15rem 0 0; font-size: 1.35rem; font-weight: 600; font-variant-numeric: tabular-nums; white-space: nowrap; }
  .meter-list { display: grid; gap: 1.1rem; }
  .meter-row { display: grid; gap: .45rem; }
  .meter-heading { display: flex; justify-content: space-between; align-items: end; flex-wrap: wrap; gap: .25rem 1rem; }
  .meter-label { display: grid; gap: .1rem; min-width: 0; }
  .meter-label .field-hint { font-size: .8rem; overflow-wrap: anywhere; }
  .meter-value { display: flex; align-items: baseline; gap: .4rem; font-variant-numeric: tabular-nums; }
  .meter-percent { min-width: 2.75rem; padding: .05rem .4rem; border-radius: var(--radius-sm, 4px); background: var(--muted);
    color: var(--muted-foreground); font-size: .8rem; text-align: center; }
  .meter-percent[data-level="warning"] { color: var(--warning); }
  .meter-percent[data-level="critical"], .meter-alert { color: var(--destructive); }
  .meter { height: .5rem; border-radius: 999px; background: var(--muted); overflow: hidden; }
  .meter-fill { height: 100%; border-radius: inherit; background: var(--primary); transition: width .3s ease; }
  .meter[data-level="warning"] .meter-fill { background: var(--warning); }
  .meter[data-level="critical"] .meter-fill { background: var(--destructive); }
  @media (max-width: 30rem) { .stat-tiles { grid-template-columns: minmax(0, 1fr); } }
  @media (prefers-reduced-motion: reduce) { .meter-fill { transition: none; } }
</style>
