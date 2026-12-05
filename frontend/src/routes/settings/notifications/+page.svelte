<script lang="ts">
  import { AtSign, Bell, BellRing, MessageCircle, Play, Volume2 } from "@lucide/svelte";
  import { onMount } from "svelte";
  import Checkbox from "#lib/components/fields/LabeledCheckbox.svelte";
  import SliderField from "#lib/components/fields/SliderField.svelte";
  import SoundRow from "#lib/components/sounds/SoundRow.svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import { desktopApp } from "#lib/connection/platform";
  import type { KindPreferences, NotificationKind, NotificationPreferences } from "#lib/notifications/notification-preferences";
  import { getNotifications, systemNotificationsSupported } from "#lib/notifications/notifications.svelte";
  import { getPokes } from "#lib/pokes/pokes.svelte";
  import { _ } from "#lib/i18n";
  import type { Sound } from "#lib/custom-sounds";
  import { SoundPreferences } from "#lib/sound-preferences.svelte";
  import { volumeRange } from "#lib/sound-settings";
  import { previewSound } from "#lib/ui-sounds";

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
    { kind: "pokes", icon: BellRing, sound: "poke" },
    { kind: "mentions", icon: AtSign, sound: "mention" },
    { kind: "directMessages", icon: MessageCircle, sound: "directMessage" },
  ] as const;

  /** Every other sound, grouped; group titles live at `settings.notifications.appSounds.<group>`. */
  const soundGroups: { group: string; title: string; sounds: Sound[] }[] = [
    { group: "chat", title: "settings.notifications.appSounds.chat", sounds: ["message"] },
    { group: "voice", title: "settings.notifications.appSounds.voice", sounds: ["connect", "disconnect", "channel", "memberJoined", "memberLeft", "activityStart", "activityEnd", "talkRequest"] },
    { group: "status", title: "settings.notifications.appSounds.status", sounds: ["mute", "unmute", "deafen", "undeafen", "afk", "back"] },
    { group: "video", title: "settings.notifications.appSounds.video", sounds: ["screenShareStart", "screenShareStop", "screenShareViewerJoined", "screenShareViewerLeft", "cameraStart", "cameraStop"] },
  ];

  const sounds = new SoundPreferences();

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

    <section class="settings-card" aria-labelledby="volume-heading">
      <div class="settings-heading">
        <h2 id="volume-heading" class="flex items-center gap-2"><Volume2 size={17} aria-hidden="true" /> {$_("settings.notifications.volumeHeading")}</h2>
        <p class="field-hint">{$_("settings.notifications.volumeHint")}</p>
      </div>
      <div class="volume">
        <SliderField label={$_("settings.notifications.volume")} unit="%" min={volumeRange.min} max={volumeRange.max} step={5}
          bind:value={() => sounds.settings.volume, (volume) => sounds.setVolume(volume)} />
        <Button variant="outline" onclick={() => previewSound("message")}><Play size={15} aria-hidden="true" /> {$_("settings.notifications.testVolume")}</Button>
      </div>
      {#if !sounds.saved}
        <p class="form-error" role="alert">{$_("settings.notifications.soundsSaveError")}</p>
      {/if}
    </section>

    {#each kinds as { kind, icon: Icon, sound: kindSound } (kind)}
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
          <SoundRow sound={kindSound} store={sounds} label={$_("settings.notifications.sound")} disabled={!active}
            enabled={settings.sound} onEnabledChange={(sound) => updateKind(kind, { sound })} />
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

    <section class="settings-card" aria-labelledby="app-sounds-heading">
      <div class="settings-heading">
        <h2 id="app-sounds-heading">{$_("settings.notifications.appSounds.title")}</h2>
        <p class="field-hint">{$_("settings.notifications.appSounds.hint")}</p>
      </div>
      {#each soundGroups as { group, title, sounds: groupSounds } (group)}
        <div class="sound-group" role="group" aria-labelledby="sounds-{group}">
          <h3 id="sounds-{group}" class="group-title">{$_(title)}</h3>
          {#each groupSounds as sound (sound)}
            <SoundRow {sound} store={sounds} />
          {/each}
        </div>
      {/each}
    </section>
  </div>
</main>

<style>
  .controls { display: grid; gap: .65rem; }
  .permission { display: grid; justify-items: start; gap: .4rem; }
  .volume { display: flex; flex-wrap: wrap; align-items: end; gap: .75rem 1rem; }
  .volume > :global(:first-child) { flex: 1 1 14rem; }
  .sound-group { display: grid; margin-top: .75rem; }
  .group-title { font-size: var(--type-small); font-weight: 600; color: var(--muted-foreground); text-transform: uppercase; letter-spacing: .04em; }
</style>
