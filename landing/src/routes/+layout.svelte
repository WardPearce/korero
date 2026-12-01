<script lang="ts">
	import './layout.css';
	import DownloadDialog from '#lib/components/DownloadDialog.svelte';
	import type { LayoutProps } from './$types';

	let { children }: LayoutProps = $props();
</script>

<svelte:head>
	<link rel="icon" href="/favicon.svg" type="image/svg+xml" />
	<meta name="theme-color" content="#0b1116" />
</svelte:head>

{@render children()}

<DownloadDialog />
