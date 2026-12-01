<script lang="ts">
  import type { AttachmentRef, AttachmentSource } from "#lib/chat/chat-attachments";
  import MessageAttachments from "./MessageAttachments.svelte";
  import MessageEmbeds from "./embeds/MessageEmbeds.svelte";

  /** Everything a message shows below its text: previews of its links, then its files. Channel and direct messages share it. */
  let { text, html, origin, onlink, attachments }: {
    text: string;
    html?: string | null;
    origin: string;
    /** Opens a link after confirmation; links open directly without it. */
    onlink?: (url: string) => void;
    attachments?: {
      source: AttachmentSource;
      /** The files' names, in the message's order. */
      names: readonly string[];
      disabled: boolean;
      ondownload: (file: AttachmentRef) => void;
    };
  } = $props();
</script>

<MessageEmbeds {text} {html} {origin} {onlink} />
{#if attachments?.names.length}
  <MessageAttachments {...attachments} />
{/if}
