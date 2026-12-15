<script lang="ts">
  import Tooltip from "#lib/components/Tooltip.svelte";
  import { resolve } from "$app/paths";
  import { page } from "$app/state";
  import { ArrowDownToLine, ArrowLeft, AudioLines, Bell, Headphones, Keyboard, MessageCircle, MonitorUp, Palette, Settings, UserRound } from "@lucide/svelte";
  import VoiceToolbar from "#lib/components/media/VoiceToolbar.svelte";
  import { desktopApp } from "#lib/connection/platform";
  import { getWorkspace } from "#lib/workspace";
  import { _ } from "#lib/i18n";
  import { rememberSettingsRoute } from "#lib/settings-route.svelte";
  let { children } = $props();
  $effect(() => rememberSettingsRoute(page.route.id));
  const githubUrl = "https://github.com/WardPearce/korero";
  const workspace = getWorkspace();
  // Stay visible when settings are showing a server other than the joined voice server.
  let connected = $derived(Boolean(workspace.activeVoice) || workspace.view.phase === "online");
  const categories = [
    { path: "/settings/general", label: "settings.nav.general", icon: Settings },
    { path: "/settings/appearance", label: "settings.nav.appearance", icon: Palette },
    { path: "/settings/chat", label: "settings.nav.chat", icon: MessageCircle },
    { path: "/settings/audio", label: "settings.nav.audio", icon: Headphones },
    { path: "/settings/screen-sharing", label: "settings.nav.screenSharing", icon: MonitorUp },
    { path: "/settings/shortcuts", label: "settings.nav.shortcuts", icon: Keyboard },
    { path: "/settings", label: "settings.nav.account", icon: UserRound },
    { path: "/settings/notifications", label: "settings.nav.notifications", icon: Bell },
    { path: "/settings/speech", label: "settings.nav.speech", icon: AudioLines },
    { path: "/settings/update", label: "settings.nav.update", icon: ArrowDownToLine },
  ] as const;
</script>

<div class="settings-shell" data-connected={connected || undefined}>
  {#if connected && !workspace.mobileVoice}
    <div class="settings-voice"><VoiceToolbar /></div>
  {/if}
  <nav class="settings-nav" aria-label={$_("settings.nav.label")}>
    <a class="settings-back" href={resolve("/")}><ArrowLeft size={16} aria-hidden="true" /> {$_("settings.nav.back")}</a>
    {#each categories as { path, label, icon: Icon } (path)}
      {#if path !== "/settings/update" || desktopApp()}
        <a href={resolve(path)} aria-current={page.route.id === path ? "page" : undefined} data-desktop-only={path === "/settings/shortcuts" || undefined}>
          <Icon size={16} aria-hidden="true" /> {$_(label)}
        </a>
      {/if}
    {/each}
    <Tooltip text={$_("settings.nav.github")}>{#snippet child({ props })}
    <a {...props} href={githubUrl} target="_blank" rel="noopener noreferrer" aria-label={$_("settings.nav.github")}>
      <svg aria-hidden="true" viewBox="0 0 24 24" fill="currentColor" width="16" height="16">
        <path d="M12 .5C5.73.5.5 5.73.5 12a11.5 11.5 0 0 0 7.86 10.92c.58.1.79-.25.79-.56v-2.17c-3.2.7-3.88-1.54-3.88-1.54-.52-1.33-1.28-1.68-1.28-1.68-1.05-.72.08-.7.08-.7 1.16.08 1.77 1.19 1.77 1.19 1.03 1.77 2.7 1.26 3.36.96.1-.75.4-1.26.73-1.55-2.55-.29-5.23-1.28-5.23-5.68 0-1.26.45-2.28 1.19-3.09-.12-.29-.52-1.46.11-3.05 0 0 .97-.31 3.18 1.18a10.9 10.9 0 0 1 5.8 0c2.2-1.49 3.17-1.18 3.17-1.18.63 1.59.23 2.76.11 3.05.74.81 1.19 1.83 1.19 3.09 0 4.41-2.69 5.38-5.25 5.67.41.36.78 1.06.78 2.14v3.17c0 .31.21.67.8.56A11.5 11.5 0 0 0 23.5 12C23.5 5.73 18.27.5 12 .5Z" />
      </svg>
      {$_("settings.nav.github")}
    </a>
    {/snippet}</Tooltip>
  </nav>
  {@render children()}
</div>
