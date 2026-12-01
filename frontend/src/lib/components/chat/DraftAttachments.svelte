<script lang="ts">
  import Tooltip from "#lib/components/Tooltip.svelte";
  import { _ } from "#lib/i18n";
  import { FileText, Play, X } from "@lucide/svelte";
  import { mediaKind, type MediaKind } from "#lib/chat/embeds";
  import MediaViewer from "./embeds/MediaViewer.svelte";

  /** Files waiting to be sent, with thumbnails of images and videos that open in a viewer before sending. */
  let { files, disabled, onremove }: {
    files: File[];
    disabled: boolean;
    onremove: (file: File) => void;
  } = $props();

  type Draft = { file: File; kind?: MediaKind; url?: string };
  let drafts = $state.raw<Draft[]>([]);
  const media = $derived(drafts.filter((draft): draft is Draft & { kind: MediaKind; url: string } => Boolean(draft.url)));
  let viewing = $state(false);
  let viewIndex = $state(0);
  const current = $derived(media[Math.min(viewIndex, media.length - 1)]);

  $effect(() => {
    const next = files.map((file) => {
      const kind = mediaKind(file.name);
      return { file, kind, url: kind ? URL.createObjectURL(file) : undefined };
    });
    drafts = next;
    return () => { for (const { url } of next) if (url) URL.revokeObjectURL(url); };
  });

  function view(draft: Draft) {
    viewIndex = Math.max(0, media.findIndex(({ file }) => file === draft.file));
    viewing = true;
  }

  function size(bytes: number) {
    if (bytes < 1024) return $_("chat.composer.bytes", { count: bytes });
    if (bytes < 1048576) return $_("chat.composer.kibibytes", { size: (bytes / 1024).toFixed(0) });
    return $_("chat.composer.mebibytes", { size: (bytes / 1048576).toFixed(1) });
  }

  const step = (by: number) => () => { viewIndex = (viewIndex + by + media.length) % media.length; };
</script>

<ul class="draft-attachments" aria-label={$_("chat.composer.attachments", { count: files.length })}>
  {#each drafts as draft (draft.file)}
    <li class="draft-attachment">
      {#if draft.url}
        <button type="button" class="draft-thumbnail" onclick={() => view(draft)}
          aria-label={$_("chat.composer.previewFile", { name: draft.file.name })}>
          {#if draft.kind === "image"}
            <img src={draft.url} alt="" draggable="false" />
          {:else}
            <video src={draft.url} muted preload="metadata" playsinline tabindex="-1" aria-hidden="true"></video>
            <span class="draft-play" aria-hidden="true"><Play size={14} /></span>
          {/if}
        </button>
      {:else}
        <div class="draft-thumbnail draft-file" aria-hidden="true"><FileText size={22} /></div>
      {/if}
      <Tooltip text={draft.file.name}>{#snippet child({ props })}
        <span {...props} class="draft-name truncate">{draft.file.name}</span>
      {/snippet}</Tooltip>
      <span class="draft-size">{size(draft.file.size)}</span>
      <Tooltip text={$_("chat.composer.removeAttachment")}>{#snippet child({ props })}
        <button {...props} type="button" class="draft-remove" {disabled} onclick={() => onremove(draft.file)}
          aria-label={$_("chat.composer.removeNamedAttachment", { name: draft.file.name })}>
          <X size={13} aria-hidden="true" />
        </button>
      {/snippet}</Tooltip>
    </li>
  {/each}
</ul>
{#if current}
  <MediaViewer bind:open={viewing} src={current.url} alt={current.file.name} kind={current.kind}
    position={media.length > 1 ? $_("chat.embed.position", { index: viewIndex + 1, count: media.length }) : undefined}
    onprevious={media.length > 1 ? step(-1) : undefined} onnext={media.length > 1 ? step(1) : undefined} />
{/if}

<style>
  .draft-attachments {
    grid-column: 1 / -1;
    display: flex;
    gap: 8px;
    margin: 0;
    padding: 0 0 4px;
    overflow-x: auto;
    list-style: none;
  }
  .draft-attachment {
    position: relative;
    display: grid;
    flex: none;
    grid-template-rows: 5.5rem auto auto;
    width: 6.5rem;
    padding: 4px;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--background);
    font-size: var(--type-small);
  }
  .draft-thumbnail {
    position: relative;
    display: grid;
    place-items: center;
    width: 100%;
    height: 100%;
    padding: 0;
    border-radius: var(--radius-sm);
    background: var(--muted);
    overflow: hidden;
  }
  button.draft-thumbnail { cursor: zoom-in; }
  button.draft-thumbnail:focus-visible { outline: var(--focus-ring); outline-offset: var(--focus-ring-offset); }
  .draft-thumbnail img, .draft-thumbnail video { width: 100%; height: 100%; object-fit: cover; pointer-events: none; }
  .draft-file { color: var(--muted-foreground); }
  .draft-play {
    position: absolute;
    display: grid;
    place-items: center;
    width: 1.75rem;
    height: 1.75rem;
    border-radius: 999px;
    background: rgb(0 0 0 / .6);
    color: white;
  }
  .draft-name { margin-top: 4px; }
  .draft-size { color: var(--muted-foreground); font-variant-numeric: tabular-nums; }
  .draft-remove {
    position: absolute;
    top: 6px;
    right: 6px;
    display: grid;
    place-items: center;
    width: 1.4rem;
    height: 1.4rem;
    border: 1px solid var(--border);
    border-radius: 999px;
    background: var(--popover);
    color: var(--muted-foreground);
  }
  .draft-remove:not(:disabled):hover { background: var(--destructive); color: var(--destructive-foreground, white); }
  .draft-remove:focus-visible { outline: 2px solid var(--ring); outline-offset: 1px; }
</style>
