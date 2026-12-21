<script lang="ts">
	import { asset, resolve } from '$app/paths';
	import Menu from '@lucide/svelte/icons/menu';
	import DownloadLink from '#lib/components/DownloadLink.svelte';

	let mobileNav = $state<HTMLDetailsElement>();

	function closeMobileNav() {
		if (mobileNav) mobileNav.open = false;
	}

	function handleMenuKeydown(event: KeyboardEvent) {
		if (event.key !== 'Escape' || !mobileNav?.open || !mobileNav.contains(document.activeElement))
			return;

		closeMobileNav();
		mobileNav.querySelector('summary')?.focus();
	}
</script>

<svelte:window onkeydown={handleMenuKeydown} />

<a
	href="#main"
	class="sr-only focus:not-sr-only focus:fixed focus:top-2 focus:left-2 focus:z-50 focus:rounded-md focus:bg-primary focus:px-3 focus:py-2 focus:text-primary-foreground"
>
	Skip to content
</a>

{#snippet navigation()}
	<a href={resolve('/#features')} onclick={closeMobileNav}>Features</a>
	<a href={resolve('/host')} onclick={closeMobileNav}>Hosting</a>
	<a href={resolve('/protocol')} onclick={closeMobileNav}>Protocol</a>
	<a href={resolve('/sdk')} onclick={closeMobileNav}>SDK</a>
	<a
		href="https://github.com/WardPearce/korero"
		target="_blank"
		rel="noopener noreferrer"
		aria-label="Kōrero on GitHub (opens in a new tab)"
		title="Kōrero on GitHub"
		class="github"
		onclick={closeMobileNav}
	>
		<svg aria-hidden="true" viewBox="0 0 24 24" fill="currentColor" width="18" height="18">
			<path
				d="M12 .5C5.73.5.5 5.73.5 12a11.5 11.5 0 0 0 7.86 10.92c.58.1.79-.25.79-.56v-2.17c-3.2.7-3.88-1.54-3.88-1.54-.52-1.33-1.28-1.68-1.28-1.68-1.05-.72.08-.7.08-.7 1.16.08 1.77 1.19 1.77 1.19 1.03 1.77 2.7 1.26 3.36.96.1-.75.4-1.26.73-1.55-2.55-.29-5.23-1.28-5.23-5.68 0-1.26.45-2.28 1.19-3.09-.12-.29-.52-1.46.11-3.05 0 0 .97-.31 3.18 1.18a10.9 10.9 0 0 1 5.8 0c2.2-1.49 3.17-1.18 3.17-1.18.63 1.59.23 2.76.11 3.05.74.81 1.19 1.83 1.19 3.09 0 4.41-2.69 5.38-5.25 5.67.41.36.78 1.06.78 2.14v3.17c0 .31.21.67.8.56A11.5 11.5 0 0 0 23.5 12C23.5 5.73 18.27.5 12 .5Z"
			/>
		</svg>
		<span>GitHub</span>
	</a>
{/snippet}

<header class="site-header">
	<div class="site-nav">
		<a href={resolve('/')} aria-label="Kōrero home" class="brand">
			<img src={asset('korero-logo.svg')} alt="" width="96" height="22" />
		</a>

		<nav aria-label="Primary" class="nav-links desktop-nav">
			{@render navigation()}
		</nav>

		<div class="header-download">
			<DownloadLink
				class="inline-flex min-h-11 items-center rounded-full bg-primary px-4 text-sm font-semibold whitespace-nowrap text-primary-foreground transition-colors hover:bg-[#94f0dd]"
			>
				Download
			</DownloadLink>
		</div>

		<details class="mobile-nav" bind:this={mobileNav}>
			<summary aria-label="Menu">
				<Menu size={20} aria-hidden="true" />
			</summary>
			<nav aria-label="Primary" class="nav-links">
				{@render navigation()}
			</nav>
		</details>
	</div>
</header>

<style>
	.site-header {
		position: sticky;
		z-index: 40;
		top: 0;
		padding: 0.85rem 1rem 0;
		font-family: Inter, ui-sans-serif, system-ui, sans-serif;
		pointer-events: none;
	}

	.site-nav {
		position: relative;
		display: flex;
		width: fit-content;
		max-width: 100%;
		align-items: center;
		gap: 0.75rem;
		margin-inline: auto;
		padding: 0.3rem 0.35rem 0.3rem 1rem;
		border: 1px solid var(--border);
		border-radius: 999px;
		background: #152129f5;
		box-shadow: 0 6px 22px #04080b46;
		backdrop-filter: blur(14px);
		pointer-events: auto;
	}

	.brand {
		display: flex;
		min-height: 2.75rem;
		align-items: center;
		padding-inline: 0.1rem;
	}

	.brand img {
		flex-shrink: 0;
	}

	.nav-links {
		display: flex;
		align-items: center;
		gap: 0.12rem;
		font-size: 0.85rem;
		font-weight: 550;
		color: var(--muted-foreground);
	}

	.nav-links a {
		display: inline-flex;
		min-height: 2.75rem;
		align-items: center;
		gap: 0.55rem;
		padding-inline: 0.65rem;
		border-radius: 0.6rem;
	}

	.nav-links a:hover {
		background: #25353e;
		color: var(--foreground);
	}

	.desktop-nav .github span,
	.mobile-nav {
		display: none;
	}

	@media (max-width: 41rem) {
		.site-nav {
			width: min(100%, 30rem);
			gap: 0.4rem;
		}

		.header-download {
			margin-left: auto;
		}

		.desktop-nav {
			display: none;
		}

		.mobile-nav {
			display: block;
		}

		.mobile-nav summary {
			display: grid;
			width: 2.75rem;
			height: 2.75rem;
			place-items: center;
			border-radius: 50%;
			color: var(--foreground);
			cursor: pointer;
			list-style: none;
		}

		.mobile-nav summary::-webkit-details-marker {
			display: none;
		}

		.mobile-nav[open] summary,
		.mobile-nav summary:hover {
			background: #25353e;
		}

		.mobile-nav .nav-links {
			position: absolute;
			top: calc(100% + 0.5rem);
			right: 0;
			min-width: 11rem;
			flex-direction: column;
			align-items: stretch;
			padding: 0.35rem;
			border: 1px solid var(--border);
			border-radius: 0.85rem;
			background: #152129;
			box-shadow: 0 12px 30px #04080b80;
		}
	}
</style>
