<script lang="ts">
  import Tooltip from "#lib/components/Tooltip.svelte";
  import { _ } from "#lib/i18n";
  import { Copy, Minus, Square, X } from "@lucide/svelte";
  import { onMount } from "svelte";
  import { isWindowMaximized, watchWindowState, windowControl } from "#lib/connection/platform";

  let maximized = $state(false);

  onMount(() => {
    void isWindowMaximized().then((value) => { maximized = value; }).catch(() => {});
    let stop: (() => void) | undefined;
    try {
      stop = watchWindowState((state) => { maximized = state.maximized; });
    } catch {
      // Not running inside the desktop bridge; the bar would not be rendered anyway.
    }
    return () => stop?.();
  });
</script>

<header class="title-bar">
  <div class="drag" aria-hidden="true"></div>
  <div class="controls">
    <Tooltip text={$_("window.minimize")} side="bottom">{#snippet child({ props })}
      <button {...props} type="button" class="button" aria-label={$_("window.minimize")} onclick={() => windowControl("minimize")}>
        <Minus size={16} aria-hidden="true" />
      </button>
    {/snippet}</Tooltip>
    <Tooltip text={$_(maximized ? "window.restore" : "window.maximize")} side="bottom">{#snippet child({ props })}
      <button {...props} type="button" class="button" aria-label={$_(maximized ? "window.restore" : "window.maximize")} onclick={() => windowControl("maximize")}>
        {#if maximized}<Copy size={13} aria-hidden="true" />{:else}<Square size={13} aria-hidden="true" />{/if}
      </button>
    {/snippet}</Tooltip>
    <Tooltip text={$_("window.close")} side="bottom">{#snippet child({ props })}
      <button {...props} type="button" class="button close" aria-label={$_("window.close")} onclick={() => windowControl("close")}>
        <X size={17} aria-hidden="true" />
      </button>
    {/snippet}</Tooltip>
  </div>
</header>

<style>
  .title-bar {
    display: flex;
    align-items: stretch;
    height: var(--titlebar-height, 38px);
    background: var(--muted);
    border-bottom: 1px solid var(--border);
    /* The whole bar is a drag handle for the frameless window. */
    -webkit-app-region: drag;
    user-select: none;
  }
  .drag {
    flex: 1;
    min-width: 0;
  }
  .controls {
    display: flex;
    align-items: stretch;
    -webkit-app-region: no-drag;
  }
  .button {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 46px;
    border: none;
    background: transparent;
    color: var(--muted-foreground);
    transition: background 0.1s ease, color 0.1s ease;
  }
  .button:hover {
    background: var(--control-hover);
    color: var(--foreground);
  }
  .close:hover {
    background: #e81123;
    color: #ffffff;
  }
</style>
