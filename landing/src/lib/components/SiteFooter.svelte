<script lang="ts">
	import { resolve } from '$app/paths';
</script>

<footer class="border-t border-border">
	<div
		class="mx-auto flex max-w-6xl flex-col gap-4 px-6 py-8 text-sm text-muted-foreground sm:flex-row sm:items-center sm:justify-between"
	>
		<img src="/korero-logo.svg" alt="Kōrero." class="h-5 self-start opacity-80 sm:self-auto" />
		<nav class="flex flex-wrap gap-x-6 gap-y-2">
			<a
				href="https://github.com/WardPearce/korero"
				target="_blank"
				rel="noopener noreferrer"
				class="hover:text-foreground"
			>
				Source on GitHub
			</a>
			<a href={resolve('/host')} class="hover:text-foreground">Host a server</a>
			<a href={resolve('/protocol')} class="hover:text-foreground">Protocol</a>
			<a href={resolve('/sdk')} class="hover:text-foreground">SDK</a>
		</nav>
	</div>
</footer>
