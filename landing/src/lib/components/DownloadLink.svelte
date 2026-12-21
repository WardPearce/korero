<script lang="ts">
	import type { Snippet } from 'svelte';
	import { openDownloadDialog } from '#lib/download-dialog.js';

	let { children, class: className }: { children: Snippet; class?: string } = $props();

	function showDownloads(event: MouseEvent) {
		if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
		event.preventDefault();
		openDownloadDialog();
	}
</script>

<a
	href="https://github.com/WardPearce/korero/releases"
	aria-haspopup="dialog"
	class={className}
	onclick={showDownloads}
>
	{@render children()}
</a>
