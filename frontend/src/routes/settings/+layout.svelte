<script lang="ts">
  import { resolve } from "$app/paths";
  import { page } from "$app/state";
  import { ArrowDownToLine, ArrowLeft, Bell, Fingerprint, Headphones, Keyboard, MessageCircle, Palette, Settings, UserRound } from "@lucide/svelte";
  import VoiceToolbar from "#lib/components/media/VoiceToolbar.svelte";
  import { desktopApp } from "#lib/connection/platform";
  import { getWorkspace } from "#lib/workspace";
  import { _ } from "#lib/i18n";
  let { children } = $props();
  const workspace = getWorkspace();
  // Stay visible when settings are showing a server other than the joined voice server.
  let connected = $derived(Boolean(workspace.activeVoice) || workspace.view.phase === "online");
  const categories = [
    { path: "/settings", label: "settings.nav.account", icon: UserRound },
    { path: "/settings/appearance", label: "settings.nav.appearance", icon: Palette },
    { path: "/settings/chat", label: "settings.nav.chat", icon: MessageCircle },
    { path: "/settings/notifications", label: "settings.nav.notifications", icon: Bell },
    { path: "/settings/audio", label: "settings.nav.audio", icon: Headphones },
    { path: "/settings/shortcuts", label: "settings.nav.shortcuts", icon: Keyboard },
    { path: "/settings/identity", label: "settings.nav.identity", icon: Fingerprint },
    { path: "/settings/general", label: "settings.nav.general", icon: Settings },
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
  </nav>
  {@render children()}
</div>
