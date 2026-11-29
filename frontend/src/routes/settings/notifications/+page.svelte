<script lang="ts">
  import { AtSign, Bell, BellRing, MessageCircle } from "@lucide/svelte";
  import { onMount } from "svelte";
  import CustomSounds from "#lib/components/CustomSounds.svelte";
  import Checkbox from "#lib/components/fields/LabeledCheckbox.svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import { desktopApp } from "#lib/connection/platform";
  import type { KindPreferences, NotificationKind, NotificationPreferences } from "#lib/notifications/notification-preferences";
  import { getNotifications, systemNotificationsSupported } from "#lib/notifications/notifications.svelte";
  import { getPokes } from "#lib/pokes/pokes.svelte";
  import { _ } from "#lib/i18n";

  const notifications = getNotifications();
  const pokes = getPokes();
  const desktop = desktopApp();
  const preferences = $derived(notifications.preferences);
  // A browser blocks system notifications until the user allows them for this site.
  const blocked = $derived(!desktop && notifications.permission === "denied");
  const needsPermission = $derived(systemNotificationsSupported && !desktop && notifications.permission === "default");
  let requesting = $state(false);

  /** Each kind's title, label and hint live at `settings.notifications.<kind>Title`, `…Label` and `…Hint`. */
  const kinds = [
    { kind: "pokes", icon: BellRing },
    { kind: "mentions", icon: AtSign },
    { kind: "directMessages", icon: MessageCircle },
  ] as const;

  onMount(() => {
    // Permission may have changed in the browser's site settings since the app started.
    if (systemNotificationsSupported) notifications.permission = Notification.permission;
  });

  function update(changes: Partial<NotificationPreferences>) {
    notifications.update((value) => ({ ...value, ...changes }));
    pokes.applyPreferences();
  }

  function updateKind(kind: NotificationKind, changes: Partial<KindPreferences>) {
    notifications.update((value) => ({ ...value, [kind]: { ...value[kind], ...changes } }));
    pokes.applyPreferences();
  }

  async function allowSystemNotifications() {
    requesting = true;
    try {
      return await notifications.requestPermission();
    } finally {
      requesting = false;
    }
  }

  async function setSystem(kind: NotificationKind, system: boolean) {
    if (system && !notifications.systemAvailable && !await allowSystemNotifications()) return;
    updateKind(kind, { system });
  }
</script>

<svelte:head><title>{$_("settings.notifications.pageTitle")}</title></svelte:head>

<main class="room-pane settings-pane">
  <header class="workspace-header">
    <div class="heading-icon"><Bell size={19} aria-hidden="true" /></div>
    <h1>{$_("settings.notifications.title")}</h1>
  </header>
  <div class="workspace settings-content">
    <section class="settings-card" aria-labelledby="notifications-heading">
      <div class="settings-heading">
        <h2 id="notifications-heading">{$_("settings.notifications.deviceHeading")}</h2>
        <p class="field-hint">{$_("settings.notifications.deviceHint")}</p>
      </div>
      <div class="controls">
        <div>
          <Checkbox label={$_("settings.notifications.allow")} bind:checked={() => preferences.enabled, (enabled) => update({ enabled })} />
          <p class="field-hint">{$_("settings.notifications.allowHint")}</p>
        </div>
        {#if systemNotificationsSupported}
          <div>
            <Checkbox label={$_("settings.notifications.previews")} disabled={!preferences.enabled}
              bind:checked={() => preferences.previews, (previews) => update({ previews })} />
            <p class="field-hint">{$_("settings.notifications.previewsHint")}</p>
          </div>
          {#if needsPermission}
            <div class="permission">
              <p class="field-hint">{$_("settings.notifications.permissionNeeded")}</p>
              <Button variant="outline" size="sm" disabled={requesting} onclick={allowSystemNotifications}>{$_("settings.notifications.allowSystem")}</Button>
            </div>
          {:else if blocked}
            <p class="field-hint">{$_("settings.notifications.permissionBlocked")}</p>
          {/if}
        {:else}
          <p class="field-hint">{$_("settings.notifications.systemUnavailable")}</p>
        {/if}
      </div>
      {#if !notifications.saved}
        <p class="form-error" role="alert">{$_("settings.notifications.saveError")}</p>
      {/if}
    </section>

    {#each kinds as { kind, icon: Icon } (kind)}
      {@const settings = preferences[kind]}
      {@const active = preferences.enabled && settings.enabled}
      <section class="settings-card" aria-labelledby="{kind}-heading">
        <div class="settings-heading">
          <h2 id="{kind}-heading" class="flex items-center gap-2"><Icon size={17} aria-hidden="true" /> {$_(`settings.notifications.${kind}Title`)}</h2>
        </div>
        <div class="controls">
          <div>
            <Checkbox label={$_(`settings.notifications.${kind}Label`)} disabled={!preferences.enabled}
              bind:checked={() => settings.enabled, (enabled) => updateKind(kind, { enabled })} />
            <p class="field-hint">{$_(`settings.notifications.${kind}Hint`)}</p>
          </div>
          <Checkbox label={$_("settings.notifications.sound")} disabled={!active} bind:checked={() => settings.sound, (sound) => updateKind(kind, { sound })} />
          {#if systemNotificationsSupported}
            <Checkbox label={$_("settings.notifications.system")} disabled={!active || blocked || requesting}
              bind:checked={() => settings.system && notifications.systemAvailable, (system) => { void setSystem(kind, system); }} />
          {/if}
          {#if kind === "pokes"}
            <div>
              <h3 class="text-sm font-medium">{$_("settings.notifications.mutedPeople")}</h3>
              {#if preferences.mutedPokers.length}
                <ul class="mt-1 grid gap-1">
                  {#each preferences.mutedPokers as entry (`${entry.serverId}/${entry.accountId}`)}
                    <li class="flex items-center justify-between gap-2">
                      <span class="min-w-0 truncate">{entry.displayName}</span>
                      <Button variant="outline" size="sm" onclick={() => pokes.unmute(entry.serverId, entry.accountId)}>{$_("settings.notifications.unmute")}</Button>
                    </li>
                  {/each}
                </ul>
              {:else}
                <p class="field-hint">{$_("settings.notifications.noMuted")}</p>
              {/if}
            </div>
          {/if}
        </div>
      </section>
    {/each}

    <CustomSounds />
  </div>
</main>

<style>
  .controls { display: grid; gap: .65rem; }
  .permission { display: grid; justify-items: start; gap: .4rem; }
</style>
