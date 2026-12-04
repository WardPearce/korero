<script lang="ts">
  import type { Snippet } from "svelte";
  import { previewImage } from "#lib/chat/link-previews";

  let { origin, url, onerror, children }: {
    origin: string;
    /** A third-party image URL from a link preview; nothing is loaded when it is empty. */
    url: string | null | undefined;
    /** The server could not fetch the image. */
    onerror?: () => void;
    /** Receives the loaded image as a data URL, or undefined while it loads, when it fails, or without a URL. */
    children: Snippet<[string | undefined]>;
  } = $props();

  let src = $state<string>();

  $effect(() => {
    src = undefined;
    if (!url) return;
    let current = true;
    void previewImage(origin, url).then((loaded) => {
      if (!current) return;
      if (loaded) src = loaded;
      else onerror?.();
    });
    return () => { current = false; };
  });
</script>

{@render children(src)}
