<script lang="ts">
  import { _ } from "#lib/i18n";
  import { getWorkspace } from "#lib/workspace";
  import MediaViewer from "./embeds/MediaViewer.svelte";

  let { stickerId }: { stickerId: string } = $props();

  const workspace = getWorkspace();
  const sticker = $derived(workspace.customEmojis.find(({ id, kind }) => id === stickerId && kind === "sticker"));
  // A deleted sticker keeps its ID in history; its image is gone, so only the placeholder shows.
  const image = $derived(sticker ? workspace.customEmojiImage(stickerId) : Promise.resolve(undefined));
  let viewing = $state(false);
</script>

{#await image}
  <div class="sticker-message sticker-loading" aria-hidden="true"></div>
{:then source}
  {#if source && sticker}
    <button type="button" class="sticker-message" aria-label={$_("chat.viewSticker", { name: sticker.name })} onclick={() => { viewing = true; }}>
      <img src={source} alt={sticker.name} title={sticker.name} draggable="false" />
    </button>
    <MediaViewer bind:open={viewing} src={source} alt={sticker.name} />
  {:else}
    <p class="sticker-deleted">{$_("chat.stickerDeleted")}</p>
  {/if}
{/await}

<style>
  .sticker-message { display: block; width: fit-content; margin-top: 2px; cursor: zoom-in; }
  .sticker-message img { display: block; width: 200px; max-width: 100%; height: auto; aspect-ratio: 1; max-height: 200px; object-fit: contain; }
  .sticker-loading { width: min(200px, 100%); aspect-ratio: 1; cursor: default; }
  .sticker-deleted { color: var(--muted-foreground); font-style: italic; }
</style>
