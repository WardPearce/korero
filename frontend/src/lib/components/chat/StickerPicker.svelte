<script lang="ts">
  import Tooltip from "#lib/components/Tooltip.svelte";
  import { _ } from "#lib/i18n";
  import { Sticker } from "@lucide/svelte";
  import type { CustomEmoji } from "korero-chat/source";
  import * as Popover from "#lib/components/ui/popover/index.js";
  import CustomEmojiGrid from "./CustomEmojiGrid.svelte";

  let { stickers, origin, disabled = false, triggerClass, onpick }: {
    stickers: readonly CustomEmoji[];
    origin?: string;
    disabled?: boolean;
    triggerClass?: string;
    onpick: (stickerId: string) => void;
  } = $props();

  let open = $state(false);
  const sorted = $derived(stickers.filter(({ kind }) => kind === "sticker").toSorted((first, second) => first.name.localeCompare(second.name)));

  function pick({ id }: CustomEmoji) {
    open = false;
    onpick(id);
  }
</script>

<Popover.Root bind:open>
  <Tooltip text={$_("chat.chooseSticker")}>{#snippet child({ props })}
    <Popover.Trigger {...props} type="button" aria-label={$_("chat.chooseSticker")} {disabled} class={triggerClass}>
      <Sticker size={17} />
    </Popover.Trigger>
  {/snippet}</Tooltip>
  <Popover.Content side="top" align="end" collisionPadding={8} class="w-auto p-0" aria-label={$_("chat.stickers")}>
    {#if open}
      <div class="stickers">
        {#if sorted.length}
          <CustomEmojiGrid items={sorted} {origin} label={({ name }) => name} size="sticker" onpick={pick} />
        {:else}
          <p class="empty">{$_("chat.noStickers")}</p>
        {/if}
      </div>
    {/if}
  </Popover.Content>
</Popover.Root>

<style>
  .stickers {
    display: flex;
    flex-direction: column;
    width: min(340px, calc(100vw - 24px));
    max-height: min(380px, 54dvh);
    background: var(--popover);
  }
  .empty { padding: 16px; color: var(--muted-foreground); font-size: var(--type-small); text-align: center; }
</style>
