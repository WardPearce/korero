<script lang="ts">
  import { Download } from "@lucide/svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import type { AttachmentRef, AttachmentSource } from "#lib/chat/chat-attachments";
  import { audioType, mediaKind } from "#lib/chat/embeds";
  import AttachmentEmbed from "./embeds/AttachmentEmbed.svelte";
  import AttachmentGallery from "./embeds/AttachmentGallery.svelte";
  import AudioAttachment from "./embeds/AudioAttachment.svelte";

  /**
   * A message's files: one preview, or a gallery when several images and videos were sent together, a player for each audio file, then their downloads.
   * The source decides where the bytes come from, such as a channel message or an encrypted direct message.
   */
  let { source, names, disabled, ondownload }: {
    source: AttachmentSource;
    /** The files' names, in the message's order. */
    names: readonly string[];
    disabled: boolean;
    ondownload: (file: AttachmentRef) => void;
  } = $props();

  const files = $derived(names.map((name, index): AttachmentRef => ({ source, index, name })));
  const media = $derived(files.flatMap((file) => {
    const kind = mediaKind(file.name);
    return kind ? [{ ...file, kind }] : [];
  }));
  const audio = $derived(files.filter((file) => audioType(file.name)));
</script>

{#if media.length === 1}
  <AttachmentEmbed file={media[0]!} />
{:else if media.length > 1}
  <AttachmentGallery files={media} />
{/if}
{#key source.key}
  {#each audio as file (file.index)}
    <AudioAttachment {file} />
  {/each}
{/key}
<div class="chat-attachments">
  {#each files as file (file.index)}
    <Button type="button" variant="outline" class="chat-attachment" {disabled} onclick={() => ondownload(file)}>
      <Download size={15} /><span class="truncate">{file.name}</span>
    </Button>
  {/each}
</div>

<style>
  .chat-attachments { display: flex; flex-wrap: wrap; gap: 0 6px; max-width: 100%; }
  .chat-attachments:empty { display: none; }
</style>
