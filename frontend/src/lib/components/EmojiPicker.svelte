<script lang="ts">
  import Tooltip from "#lib/components/Tooltip.svelte";
  import { _ } from "#lib/i18n";
  import type { Snippet } from "svelte";
  import type { Picker } from "emoji-picker-element";
  import type { CustomEmoji } from "korero-chat/source";
  import CustomEmojiGrid from "#lib/components/chat/CustomEmojiGrid.svelte";
  import emojiData from "emoji-picker-element-data/en/github/data.json?url";
  import * as Popover from "#lib/components/ui/popover/index.js";
  import { pushRecentEmoji, readRecentEmoji, saveRecentEmoji } from "#lib/recent-emoji";

  let {
    open = $bindable(false),
    disabled = false,
    label,
    triggerClass,
    side = "top",
    align = "end",
    onpick,
    customEmojis = [],
    origin,
    oncustom,
    children,
  }: {
    open?: boolean;
    disabled?: boolean;
    label?: string;
    triggerClass?: string;
    side?: "top" | "bottom" | "left" | "right";
    align?: "start" | "center" | "end";
    onpick: (emoji: string) => void;
    /** The server's catalog. Its emojis get their own tab when `oncustom` is set. */
    customEmojis?: readonly CustomEmoji[];
    origin?: string;
    oncustom?: (emoji: CustomEmoji) => void;
    children: Snippet;
  } = $props();

  let recent = $state<string[]>([]);
  let tab = $state<"unicode" | "server">("unicode");
  const serverEmojis = $derived(oncustom ? customEmojis.filter(({ kind }) => kind === "emoji")
    .toSorted((first, second) => first.name.localeCompare(second.name)) : []);

  $effect(() => {
    if (open) recent = readRecentEmoji();
  });

  function pick(emoji: string) {
    recent = pushRecentEmoji(recent, emoji);
    saveRecentEmoji(recent);
    onpick(emoji);
  }

  function pickCustom(emoji: CustomEmoji) {
    open = false;
    oncustom?.(emoji);
  }

  function mountPicker(container: HTMLDivElement) {
    let mounted = true;
    let picker: Picker | undefined;
    void import("emoji-picker-element").then(({ Picker }) => {
      if (!mounted) return;
      picker = new Picker({ dataSource: emojiData });
      // The built-in favourites bar ranks by frequency; the recently used row replaces it.
      const style = document.createElement("style");
      style.textContent = ".favorites { display: none !important; }";
      picker.shadowRoot?.append(style);
      picker.addEventListener("emoji-click", ({ detail }) => {
        if (detail.unicode) pick(detail.unicode);
      });
      container.replaceChildren(picker);
    }).catch(() => {
      if (mounted) container.textContent = $_("emoji.loadError");
    });
    return () => {
      mounted = false;
      picker?.remove();
    };
  }
</script>

<Popover.Root bind:open>
  <Tooltip text={label ?? $_("emoji.choose")}>{#snippet child({ props })}
    <Popover.Trigger {...props} type="button" aria-label={label ?? $_("emoji.choose")} {disabled} class={triggerClass}>
      {@render children()}
    </Popover.Trigger>
  {/snippet}</Tooltip>
  <Popover.Content {side} {align} class="w-auto p-0" aria-label={$_("emoji.picker")}>
    {#if open && serverEmojis.length > 0}
      <div class="tabs" role="group" aria-label={$_("emoji.picker")}>
        <button type="button" aria-pressed={tab === "unicode"} onclick={() => { tab = "unicode"; }}>{$_("emoji.unicodeCategory")}</button>
        <button type="button" aria-pressed={tab === "server"} onclick={() => { tab = "server"; }}>{$_("emoji.serverCategory")}</button>
      </div>
    {/if}
    {#if open && tab === "server" && serverEmojis.length > 0}
      <div class="server-emojis">
        <CustomEmojiGrid items={serverEmojis} {origin} label={({ name }) => `:${name}:`} onpick={pickCustom} />
      </div>
    {:else if open}
      <div class="picker" {@attach mountPicker}></div>
      {#if recent.length > 0}
        <div class="recent" role="group" aria-label={$_("emoji.recent")}>
          {#each recent as emoji (emoji)}
            <button type="button" class="recent-emoji" aria-label={emoji} onclick={() => pick(emoji)}>{emoji}</button>
          {/each}
        </div>
      {/if}
    {/if}
  </Popover.Content>
</Popover.Root>

<style>
  .tabs {
    display: flex;
    gap: 2px;
    padding: 4px;
    border-bottom: 1px solid var(--border);
    background: var(--popover);
  }
  .tabs button {
    flex: 1;
    padding: 4px 8px;
    border-radius: var(--radius-sm);
    color: var(--muted-foreground);
    font-size: var(--type-small);
  }
  .tabs button:hover { background: var(--control-hover); }
  .tabs button[aria-pressed="true"] { background: var(--control-hover); color: var(--foreground); font-weight: 600; }
  .server-emojis {
    display: flex;
    flex-direction: column;
    width: min(315px, calc(100vw - 24px));
    height: min(360px, 54dvh);
    background: var(--popover);
  }

  .recent {
    display: grid;
    grid-template-columns: repeat(8, 2.375rem);
    justify-content: space-around;
    width: min(315px, calc(100vw - 24px));
    padding: 2px 0;
    border-top: 1px solid var(--border);
    background: var(--popover);
  }

  .recent-emoji {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 2.375rem;
    height: 2.375rem;
    border-radius: 100%;
    font-size: 1.375rem;
    line-height: 1;
  }

  .recent-emoji:hover {
    background: var(--control-hover);
  }

  .recent-emoji:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: -2px;
  }

  .picker :global(emoji-picker) {
    width: min(315px, calc(100vw - 24px));
    height: min(360px, 54dvh);
    --background: var(--popover);
    --border-color: var(--border);
    --button-hover-background: var(--control-hover);
    --indicator-color: var(--primary);
    --input-border-color: var(--input);
    --input-font-color: var(--popover-foreground);
    --category-font-color: var(--muted-foreground);
    --outline-color: var(--ring);
  }
</style>
