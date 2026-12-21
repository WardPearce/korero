<script lang="ts">
	import { asset, resolve } from '$app/paths';
	import DownloadLink from '#lib/components/DownloadLink.svelte';
</script>

<footer class="site-footer">
	<div class="footer-brand">
		<a href={resolve('/')} aria-label="Kōrero home">
			<img src={asset('korero-logo.svg')} alt="" width="108" height="25" />
		</a>
		<p>Kōrero means conversation in te reo Māori.</p>
	</div>

	<nav aria-label="Footer">
		<div>
			<h2>Product</h2>
			<ul>
				<li><a href={resolve('/#features')}>Features</a></li>
				<li><DownloadLink>Download Kōrero</DownloadLink></li>
				<li><a href={resolve('/host')}>Hosting guide</a></li>
			</ul>
		</div>
		<div>
			<h2>Developers</h2>
			<ul>
				<li><a href={resolve('/protocol')}>Protocol</a></li>
				<li><a href={resolve('/sdk')}>TypeScript SDK</a></li>
				<li><a href="https://github.com/WardPearce/korero">Source on GitHub</a></li>
			</ul>
		</div>
		<div>
			<h2>Project</h2>
			<ul>
				<li><a href="https://github.com/WardPearce/korero/releases">All releases</a></li>
				<li><a href="https://github.com/WardPearce/korero/issues">Issue tracker</a></li>
			</ul>
		</div>
	</nav>
</footer>

<style>
	.site-footer {
		display: grid;
		width: min(70rem, 100% - clamp(1rem, 3.4vw, 2rem) * 2);
		grid-template-columns: minmax(0, 1fr) minmax(0, 1.4fr);
		align-items: start;
		gap: 1.75rem 2.25rem;
		margin: 0 auto 1.5rem;
		padding: clamp(1.2rem, 3.5vw, 2.2rem);
		border: 1px solid var(--border);
		border-radius: 1.2rem;
		background: #111a21;
		color: var(--muted-foreground);
		font-family: Inter, ui-sans-serif, system-ui, sans-serif;
		font-size: 0.875rem;
	}

	.footer-brand a {
		display: inline-flex;
		min-height: 2rem;
		align-items: center;
	}

	.footer-brand p {
		margin-top: 0.5rem;
	}

	nav {
		display: grid;
		grid-template-columns: repeat(3, minmax(0, 1fr));
		gap: 1.25rem;
	}

	nav h2 {
		color: var(--foreground);
		font-size: 0.875rem;
		font-weight: 650;
		letter-spacing: normal;
	}

	nav ul {
		display: grid;
		gap: 0.55rem;
		margin-top: 0.65rem;
	}

	nav :global(a:hover) {
		color: var(--foreground);
		text-decoration: underline;
		text-underline-offset: 0.25em;
	}

	@media (max-width: 45rem) {
		.site-footer {
			grid-template-columns: minmax(0, 1fr);
		}
	}

	@media (max-width: 28rem) {
		nav {
			grid-template-columns: repeat(2, minmax(0, 1fr));
		}
	}
</style>
