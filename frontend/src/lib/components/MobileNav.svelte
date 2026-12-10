<script lang="ts">
  import { resolve } from "$app/paths";
  import { AudioLines, ListTree, Server, Settings2 } from "@lucide/svelte";
  import { _ } from "#lib/i18n";
  import { settingsEntryRoute } from "#lib/settings-route.svelte";
  import type { MobilePane, RoomView } from "#lib/workspace";

  let { onWorkspace, pane, roomView, onopen, onchat }: {
    /** False on the settings page. */
    onWorkspace: boolean;
    pane: MobilePane;
    roomView: RoomView;
    onopen: (pane: MobilePane) => void;
    onchat: () => void;
  } = $props();
</script>

<nav class="mobile-nav" aria-label={$_("app.workspaceNav")}>
  <button aria-current={onWorkspace && pane === "servers" ? "page" : undefined} onclick={() => onopen("servers")}><Server size={18} /> {$_("app.navServers")}</button>
  <button aria-current={onWorkspace && pane === "channels" ? "page" : undefined} onclick={() => onopen("channels")}><ListTree size={18} /> {$_("app.navChannels")}</button>
  <button aria-current={onWorkspace && pane === "room" && roomView === "chat" ? "page" : undefined} onclick={onchat}><AudioLines size={18} /> {$_("app.navChat")}</button>
  <a href={resolve(settingsEntryRoute())} aria-current={!onWorkspace ? "page" : undefined}><Settings2 size={18} /> {$_("app.navSettings")}</a>
</nav>
