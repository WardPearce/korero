<script lang="ts">
  import { Button } from "#lib/components/ui/button/index.js";
  import { messageFrom, type ServerInfo } from "#lib/connection/client";
  import { _ } from "#lib/i18n";

  /** Loads server administration on demand, since most members never open it. */
  let { origin, info, title, permissions, bannerImageUrl, onclose }: {
    origin: string;
    info: ServerInfo;
    title: string;
    permissions: string[];
    bannerImageUrl: string | null;
    onclose: () => void;
  } = $props();
</script>

{#await import("#lib/components/servers/ServerAdministration.svelte") then { default: ServerAdministration }}
  <ServerAdministration {origin} {title} {permissions} extended={Boolean(info.extendedServerAdministration)}
    bannerSupported={info.bannerImageUrl !== undefined} {bannerImageUrl} {onclose} />
{:catch error}
  <div class="workspace">
    <p class="form-error" role="alert">{messageFrom(error)}</p>
    <Button onclick={onclose}>{$_("admin.backToChat")}</Button>
  </div>
{/await}
