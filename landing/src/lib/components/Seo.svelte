<script lang="ts">
	import { page } from '$app/state';
	import { siteName, siteUrl } from '#lib/seo.js';

	interface Props {
		/** Full document title. */
		title: string;
		description: string;
		/** Path to use for the canonical URL. Defaults to the current page. */
		path?: string;
		/** Open Graph type. */
		type?: 'website' | 'article';
		/** Set to true for pages that should stay out of search results. */
		noindex?: boolean;
		/** Structured data rendered as JSON-LD. */
		jsonLd?: Record<string, unknown> | Record<string, unknown>[];
	}

	let { title, description, path, type = 'website', noindex = false, jsonLd }: Props = $props();

	const canonical = $derived(new URL(path ?? page.url.pathname, `${siteUrl}/`).href);
	const image = `${siteUrl}/og.png`;

	function serializeJsonLd(value: Record<string, unknown> | Record<string, unknown>[]) {
		return JSON.stringify(value)
			.replace(/</g, '\\u003c')
			.replace(/&/g, '\\u0026')
			.replace(/>/g, '\\u003e');
	}
</script>

<svelte:head>
	<title>{title}</title>
	<meta name="description" content={description} />
	<link rel="canonical" href={canonical} />
	<meta
		name="robots"
		content={noindex ? 'noindex, nofollow' : 'index, follow, max-image-preview:large'}
	/>

	<meta property="og:site_name" content={siteName} />
	<meta property="og:type" content={type} />
	<meta property="og:title" content={title} />
	<meta property="og:description" content={description} />
	<meta property="og:url" content={canonical} />
	<meta property="og:locale" content="en_NZ" />
	<meta property="og:image" content={image} />
	<meta property="og:image:type" content="image/png" />
	<meta property="og:image:width" content="1200" />
	<meta property="og:image:height" content="630" />
	<meta property="og:image:alt" content={`${siteName} wordmark on a dark background`} />

	<meta name="twitter:card" content="summary_large_image" />
	<meta name="twitter:title" content={title} />
	<meta name="twitter:description" content={description} />
	<meta name="twitter:image" content={image} />
	<meta name="twitter:image:alt" content={`${siteName} wordmark on a dark background`} />

	{#if jsonLd}
		<svelte:element this={'script'} type="application/ld+json">
			{serializeJsonLd(jsonLd)}
		</svelte:element>
	{/if}
</svelte:head>
