<script lang="ts">
  import { _, locale } from "#lib/i18n";
  import { timeOptions } from "#lib/time-format";
  import { onMount } from "svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import { Input } from "#lib/components/ui/input/index.js";
  import SelectField from "#lib/components/fields/SelectField.svelte";
  import { apiFor, messageFrom, requestError } from "#lib/connection/client";

  let { origin }: { origin: string } = $props();
  type AuditPage = Extract<Awaited<ReturnType<ReturnType<typeof apiFor>["admin"]["audit"]["get"]>>["data"], { events: unknown }>;
  const categories = [
    { value: "all", label: "audit.categories.all" }, { value: "account", label: "audit.categories.account" },
    { value: "connection", label: "audit.categories.connection" }, { value: "voice", label: "audit.categories.voice" },
    { value: "channel", label: "audit.categories.channel" }, { value: "role", label: "audit.categories.role" },
    { value: "moderation", label: "audit.categories.moderation" }, { value: "invitation", label: "audit.categories.invitation" },
    { value: "server", label: "audit.categories.server" }, { value: "message", label: "audit.categories.message" },
  ];
  const actionLabels: Record<string, string> = {
    "account.registered": "audit.actions.accountRegistered",
    "account.profile_changed": "audit.actions.accountProfileChanged",
    "account.muted": "audit.actions.accountMuted",
    "account.unmuted": "audit.actions.accountUnmuted",
    "account.deafened": "audit.actions.accountDeafened",
    "account.undeafened": "audit.actions.accountUndeafened",
    "account.marked_afk": "audit.actions.accountMarkedAfk",
    "connection.opened": "audit.actions.connectionOpened",
    "connection.closed": "audit.actions.connectionClosed",
    "voice.joined": "audit.actions.voiceJoined",
    "voice.left": "audit.actions.voiceLeft",
    "channel.moved": "audit.actions.channelMoved",
    "moderation.kick": "audit.actions.moderationKick",
    "moderation.ban": "audit.actions.moderationBan",
    "moderation.unban": "audit.actions.moderationUnban",
    "server.motd_changed": "audit.actions.serverMotdChanged",
    "server.default_role_changed": "audit.actions.serverDefaultRoleChanged",
    "role.renamed": "audit.actions.roleRenamed",
    "role.display_changed": "audit.actions.roleDisplayChanged",
    "role.talk_power_changed": "audit.actions.roleTalkPowerChanged",
    "talk.granted": "audit.actions.talkGranted",
    "talk.revoked": "audit.actions.talkRevoked",
    "talk.request_dismissed": "audit.actions.talkRequestDismissed",
    "server.voice_quality_changed": "audit.actions.serverVoiceQualityChanged",
    "server.afk_timeout_changed": "audit.actions.serverAfkTimeoutChanged",
  };
  let audit = $state.raw<AuditPage | null>(null);
  let pages = $state<(number | undefined)[]>([undefined]);
  let category = $state("all");
  let actorId = $state("");
  let filters = $state.raw({ category: "all", actorId: "" });
  let busy = $state(false);
  let error = $state("");
  const formatTime = $derived(new Intl.DateTimeFormat($locale, { dateStyle: "medium", timeStyle: "medium", ...$timeOptions }));

  onMount(() => { void load([undefined], filters); });

  async function load(nextPages: (number | undefined)[], nextFilters = filters) {
    if (busy) return;
    busy = true;
    error = "";
    try {
      const response = await apiFor(origin).admin.audit.get({ query: {
        before: nextPages.at(-1), prefix: nextFilters.category === "all" ? undefined : nextFilters.category,
        actorId: nextFilters.actorId || undefined,
      } });
      if (response.error) throw requestError(response.error);
      if (!response.data || !("events" in response.data)) throw requestError({ value: response.data });
      audit = response.data;
      pages = nextPages;
      filters = nextFilters;
    } catch (reason) {
      error = messageFrom(reason);
    } finally {
      busy = false;
    }
  }

  function words(value: string) {
    const label = value.replace(/([a-z])([A-Z])/g, "$1 $2").replace(/[._]/g, " ");
    return label.charAt(0).toUpperCase() + label.slice(1);
  }

  function detail(key: string, value: NonNullable<AuditPage["events"][number]["details"]>[string]) {
    if (key === "bitrate" || key === "previousBitrate") return typeof value === "number" ? $_("fields.bitrate.rate", { rate: value / 1000 }) : $_("audit.serverConfiguration");
    if (value === null) return "—";
    if (Array.isArray(value)) return value.map(words).join(", ") || $_("audit.none");
    if (typeof value === "boolean") return value ? $_("common.yes") : $_("common.no");
    return String(value);
  }
</script>

<section aria-label={$_("audit.label")} class="audit-log" aria-busy={busy}>
  <form class="audit-filters" onsubmit={(event) => {
    event.preventDefault();
    void load([undefined], { category, actorId: actorId.trim() });
  }}>
    <SelectField label={$_("audit.eventType")} options={categories.map((option) => ({ ...option, label: $_(option.label) }))} bind:value={category} disabled={busy} />
    <label>{$_("audit.actorId")}
      <Input bind:value={actorId} disabled={busy} maxlength={36} pattern="[a-f0-9]{8}[-][a-f0-9]{4}[-][a-f0-9]{4}[-][a-f0-9]{4}[-][a-f0-9]{12}" />
    </label>
    <Button variant="outline" type="submit" disabled={busy}>{$_("audit.applyFilters")}</Button>
    <Button variant="outline" type="button" disabled={busy} onclick={() => load([undefined])}>{$_("common.refresh")}</Button>
  </form>
  {#if error}<p class="form-error" role="alert">{error}</p>{/if}
  {#if busy}<p class="field-hint" role="status">{$_("audit.loading")}</p>{/if}
  {#if audit?.events.length}
    <ol class="audit-events">
      {#each audit.events as event (event.id)}
        <li>
          <div class="audit-heading">
            <strong>{actionLabels[event.action] ? $_(actionLabels[event.action]) : words(event.action)}</strong>
            <time class="field-hint" datetime={new Date(event.createdAt).toISOString()}>{formatTime.format(event.createdAt)}</time>
          </div>
          <p>
            {event.actorName ?? event.actorId ?? $_("audit.server")}
            {#if event.targetId && event.targetId !== event.actorId}
              <span class="field-hint"> · {event.targetName ?? event.details?.channelName ?? event.targetId}</span>
            {/if}
          </p>
          {#if event.actorId || event.targetId || event.details}
            <details>
              <summary>{$_("audit.details")}</summary>
              <dl>
                {#if event.actorId}<dt>{$_("audit.actorId")}</dt><dd>{event.actorId}</dd>{/if}
                {#if event.targetId && event.targetId !== event.actorId}<dt>{$_("audit.target")}</dt><dd>{event.targetId}</dd>{/if}
                {#each Object.entries(event.details ?? {}) as [key, value] (key)}
                  <dt>{words(key)}</dt><dd>{detail(key, value)}</dd>
                {/each}
              </dl>
            </details>
          {/if}
        </li>
      {/each}
    </ol>
  {:else if audit && !busy}
    <p class="field-hint">{$_("audit.empty")}</p>
  {/if}
  {#if pages.length > 1 || audit?.next}
    <div class="dialog-actions">
      <Button variant="outline" disabled={busy || pages.length < 2} onclick={() => load(pages.slice(0, -1))}>{$_("audit.newer")}</Button>
      <Button variant="outline" disabled={busy || !audit?.next} onclick={() => load([...pages, audit?.next ?? undefined])}>{$_("audit.older")}</Button>
    </div>
  {/if}
</section>

<style>
  .audit-log, .audit-filters { display: grid; gap: .75rem; }
  .audit-filters { grid-template-columns: repeat(auto-fit, minmax(min(100%, 11rem), 1fr)); align-items: end; }
  .audit-events { display: grid; gap: .5rem; padding: 0; list-style: none; }
  .audit-events li { padding: .75rem; border: 1px solid var(--border); border-radius: var(--radius-md); background: var(--card); overflow-wrap: anywhere; }
  .audit-heading { display: flex; justify-content: space-between; align-items: baseline; gap: .25rem 1rem; flex-wrap: wrap; }
  details { margin-top: .25rem; color: var(--muted-foreground); }
  summary { width: fit-content; cursor: pointer; }
  dl { display: grid; grid-template-columns: minmax(6rem, max-content) minmax(0, 1fr); gap: .25rem .75rem; margin: .5rem 0 0; }
  dd { margin: 0; }
</style>
