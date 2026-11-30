<script lang="ts">
  import { Download } from "@lucide/svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import type { AttachmentRef } from "#lib/chat/chat-attachments";
  import { mediaKind } from "#lib/chat/embeds";
  import type { Message } from "#lib/connection/client";
  import AttachmentEmbed from "./embeds/AttachmentEmbed.svelte";
  import AttachmentGallery from "./embeds/AttachmentGallery.svelte";

  /** A channel message's files: one preview, or a gallery when several images and videos were sent together, then their downloads. */
  let { origin, connectionId, message, disabled, ondownload }: {
    origin: string;
    connectionId: string;
    message: Pick<Message, "id" | "attachments">;
    disabled: boolean;
    ondownload: (file: AttachmentRef) => void;
  } = $props();

  const files = $derived((message.attachments ?? []).map(({ name }, index) => ({ messageId: message.id, index, name })));
  const media = $derived(files.flatMap((file) => {
    const kind = mediaKind(file.name);
    return kind ? [{ ...file, kind }] : [];
  }));
</script>

{#if media.length === 1}
  <AttachmentEmbed {origin} {connectionId} file={media[0]!} />
{:else if media.length > 1}
  <AttachmentGallery {origin} {connectionId} messageId={message.id} files={media} />
{/if}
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
