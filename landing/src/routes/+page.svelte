<script lang="ts">
	import { asset, resolve } from '$app/paths';
	import ArrowRight from '@lucide/svelte/icons/arrow-right';
	import AudioLines from '@lucide/svelte/icons/audio-lines';
	import CodeXml from '@lucide/svelte/icons/code-xml';
	import Download from '@lucide/svelte/icons/download';
	import Fingerprint from '@lucide/svelte/icons/fingerprint';
	import Gamepad2 from '@lucide/svelte/icons/gamepad-2';
	import ListTree from '@lucide/svelte/icons/list-tree';
	import LockKeyhole from '@lucide/svelte/icons/lock-keyhole';
	import MessagesSquare from '@lucide/svelte/icons/messages-square';
	import MonitorUp from '@lucide/svelte/icons/monitor-up';
	import Server from '@lucide/svelte/icons/server';
	import ShieldCheck from '@lucide/svelte/icons/shield-check';
	import Smile from '@lucide/svelte/icons/smile';
	import CodeBlock from '#lib/components/CodeBlock.svelte';
	import DownloadLink from '#lib/components/DownloadLink.svelte';
	import Seo from '#lib/components/Seo.svelte';
	import SiteFooter from '#lib/components/SiteFooter.svelte';
	import SiteHeader from '#lib/components/SiteHeader.svelte';
	import { siteDescription, siteName, siteUrl } from '#lib/seo.js';

	const features = [
		{
			icon: AudioLines,
			title: 'Drop-in voice',
			body: 'Jump into a room and talk. Switch between voice activation and push-to-talk, with noise suppression either way.'
		},
		{
			icon: MonitorUp,
			title: 'Screen sharing',
			body: 'Share a window or your whole screen with audio. Keep your camera on while you present.'
		},
		{
			icon: MessagesSquare,
			title: 'Rich channel chat',
			body: 'Send voice memos and files, reply in context, and pin the messages you want everyone to find.'
		},
		{
			icon: LockKeyhole,
			title: 'Encrypted DMs',
			body: 'Verify each other with a safety code and send end-to-end encrypted messages and attachments.'
		},
		{
			icon: ListTree,
			title: 'Channels within channels',
			body: 'Nest rooms to match your community. Set permissions by role or put a password on a channel.'
		},
		{
			icon: Smile,
			title: 'Custom emoji and stickers',
			body: 'Bring your group’s in-jokes to chat with your own emoji, stickers and notification sounds.'
		},
		{
			icon: Fingerprint,
			title: 'Start without signing up',
			body: 'Create your identity on your device. Link a phone with a QR code or set up an optional recovery account.'
		},
		{
			icon: ShieldCheck,
			title: 'Moderation and retention',
			body: 'Manage invites, roles and bans, review changes in the audit log, and decide how long messages are kept.'
		}
	];

	const dockerCommand = [
		'docker run -d --name korero \\',
		'  --restart unless-stopped \\',
		'  -p 8443:8443 \\',
		'  -p 8444:8444/udp \\',
		'  -p 8444:8444/tcp \\',
		'  -v korero-data:/data \\',
		'  -e VOICE_DATA_DIR=/data \\',
		'  wardpearce/korero-server:latest',
		'docker logs korero'
	].join('\n');

	const sdkExample = [
		'const channel =',
		'  client.channel(channelId);',
		'await channel.follow();',
		'await channel.send("Kia ora!");'
	].join('\n');

	const canonicalUrl = siteUrl + '/';

	const structuredData = {
		'@context': 'https://schema.org',
		'@graph': [
			{
				'@type': 'WebSite',
				'@id': canonicalUrl + '#website',
				name: siteName,
				url: canonicalUrl,
				description: siteDescription,
				inLanguage: 'en-NZ'
			},
			{
				'@type': 'SoftwareApplication',
				'@id': canonicalUrl + '#application',
				name: siteName,
				url: canonicalUrl,
				description: siteDescription,
				applicationCategory: 'CommunicationApplication',
				applicationSubCategory: 'Voice and chat',
				operatingSystem: 'Windows, macOS, Linux, Android',
				isAccessibleForFree: true,
				offers: { '@type': 'Offer', price: 0, priceCurrency: 'NZD' },
				license: 'https://github.com/WardPearce/korero/blob/main/LICENSE',
				sameAs: ['https://github.com/WardPearce/korero']
			}
		]
	};
</script>

<Seo
	title="Kōrero | Self-hosted voice and chat"
	description={siteDescription}
	jsonLd={structuredData}
/>

<SiteHeader />

{#snippet getApp()}
	<DownloadLink
		class="inline-flex min-h-12 items-center justify-center gap-2 rounded-full bg-primary px-6 text-sm font-semibold text-primary-foreground transition-colors hover:bg-[#94f0dd]"
	>
		<Download size={17} aria-hidden="true" />
		Download Kōrero
	</DownloadLink>
{/snippet}

<main id="main" class="home" tabindex="-1">
	<section class="hero shell" aria-labelledby="hero-title">
		<div class="hero-copy">
			<h1 id="hero-title"><span>Your people.</span> <span>Your server.</span></h1>
			<p class="hero-lead">
				Kōrero is open-source voice and chat for your community. Talk, play and share your screen on
				a server you control.
			</p>
			<div class="actions">
				{@render getApp()}
				<a class="secondary-action" href={resolve('/host')}>
					Host a server <ArrowRight size={16} aria-hidden="true" />
				</a>
			</div>
		</div>
		<figure class="hero-preview">
			<img
				src={asset('previews/voice-and-chat.webp')}
				width="1800"
				height="1125"
				fetchpriority="high"
				alt="The Lobby chat on Kōrero’s Campfire server, with a pinned message and a voice memo"
			/>
		</figure>
	</section>

	<section id="features" class="feature-section shell" aria-labelledby="features-title">
		<h2 id="features-title">Everything you need to hang out</h2>
		<ul class="feature-grid">
			{#each features as feature (feature.title)}
				<li class="feature">
					<span class="feature-icon"><feature.icon size={19} aria-hidden="true" /></span>
					<h3>{feature.title}</h3>
					<p>{feature.body}</p>
				</li>
			{/each}
		</ul>
	</section>

	<section class="showcase shell" aria-labelledby="showcase-title">
		<h2 id="showcase-title">See Kōrero in action</h2>

		<article class="showcase-row">
			<div class="showcase-copy">
				<Gamepad2 size={25} class="text-primary" aria-hidden="true" />
				<h3>Make a night of it.</h3>
				<p>
					Queue up videos in a Watch Party, sketch together on a Whiteboard, or play chess,
					backgammon or tic-tac-toe right inside a voice channel.
				</p>
			</div>
			<figure class="showcase-art activity-art">
				<img
					src={asset('previews/whiteboard.webp')}
					width="1250"
					height="781"
					loading="lazy"
					decoding="async"
					alt="Two members planning game night on a shared Whiteboard"
				/>
			</figure>
		</article>

		<article class="showcase-row reverse">
			<div class="showcase-copy">
				<LockKeyhole size={25} class="text-primary" aria-hidden="true" />
				<h3>Talk one to one.</h3>
				<p>
					Compare a safety code with a friend to verify the conversation. If your server keeps
					messages, friends can pick them up when they’re back online.
				</p>
			</div>
			<figure class="showcase-art private-art">
				<img
					src={asset('previews/mobile-direct-messages.webp')}
					width="650"
					height="1324"
					loading="lazy"
					decoding="async"
					alt="A mobile direct message conversation with a Safety code button and a file attachment"
				/>
			</figure>
		</article>

		<article id="host" class="showcase-row">
			<div class="showcase-copy">
				<Server size={25} class="text-primary" aria-hidden="true" />
				<h3>Run it where you want.</h3>
				<p>
					Start Kōrero on a spare Linux machine or a VPS with Docker or the install script. Claim
					the server in the app, decide who can join, and share an invite.
				</p>
				<a class="text-link" href={resolve('/host')}>
					Read the hosting guide <ArrowRight size={16} aria-hidden="true" />
				</a>
			</div>
			<div class="showcase-art code-art">
				<CodeBlock lang="bash" label="Run with Docker" code={dockerCommand} />
			</div>
		</article>

		<article id="protocol" class="showcase-row reverse">
			<div class="showcase-copy">
				<CodeXml size={25} class="text-primary" aria-hidden="true" />
				<h3>Build on an open protocol.</h3>
				<p>
					Write a bot, build a client, or connect your tools. Use the TypeScript SDK or talk
					directly to the documented v2 protocol.
				</p>
				<div class="text-links">
					<a class="text-link" href={resolve('/sdk')}>
						TypeScript SDK <ArrowRight size={16} aria-hidden="true" />
					</a>
					<a class="text-link" href={resolve('/protocol')}>
						Protocol reference <ArrowRight size={16} aria-hidden="true" />
					</a>
				</div>
			</div>
			<div class="showcase-art code-art sdk-art">
				<CodeBlock
					lang="typescript"
					label="Send a message with the TypeScript SDK"
					code={sdkExample}
				/>
			</div>
		</article>
	</section>

	<section id="get" class="download shell" aria-labelledby="get-title">
		<h2 id="get-title">Start a conversation.</h2>
		<p>Free to download on Windows, macOS, Linux and Android.</p>
		<div class="actions">
			{@render getApp()}
			<a class="secondary-action" href="https://github.com/WardPearce/korero/releases">
				Browse releases <ArrowRight size={16} aria-hidden="true" />
			</a>
		</div>
	</section>
</main>

<SiteFooter />

<style>
	.home {
		--page-width: 70rem;
		--home-gutter: clamp(1rem, 3.4vw, 2rem);
		padding-block: 1.35rem clamp(4rem, 8vw, 7rem);
		background: radial-gradient(ellipse 65rem 40rem at 50% 40rem, #122027, transparent);
		font-family: Inter, ui-sans-serif, system-ui, sans-serif;
	}

	.shell {
		width: min(var(--page-width), 100% - var(--home-gutter) * 2);
		margin-inline: auto;
	}

	h1,
	h2,
	h3 {
		text-wrap: balance;
	}

	h2 {
		font-size: clamp(1.95rem, 4vw, 3rem);
		font-weight: 700;
		line-height: 1.12;
		letter-spacing: -0.045em;
	}

	.hero {
		position: relative;
		isolation: isolate;
		overflow: clip;
		border: 1px solid var(--border);
		border-radius: 1.6rem;
		padding: clamp(2.5rem, 4.9vw, 4.125rem) clamp(0.8rem, 4.8vw, 4rem) clamp(0.8rem, 3vw, 2.4rem);
		background:
			radial-gradient(ellipse 70% 55% at 50% 18%, #1b3a40, transparent),
			linear-gradient(160deg, #14222c, #111a22 60%, #10262a);
	}

	.hero::before {
		position: absolute;
		z-index: -1;
		inset: 0;
		background-image:
			linear-gradient(to right, #87e1cf13 1px, transparent 1px),
			linear-gradient(to bottom, #87e1cf13 1px, transparent 1px);
		background-position: center top;
		background-size: 2.75rem 2.75rem;
		mask-image: radial-gradient(ellipse 75% 76% at 50% 43%, #000, transparent 88%);
		content: '';
	}

	.hero-copy {
		text-align: center;
	}

	.hero h1 {
		font-size: clamp(2.8rem, 6.8vw, 5.25rem);
		font-weight: 760;
		line-height: 1.01;
		letter-spacing: -0.065em;
	}

	.hero h1 span {
		display: inline-block;
	}

	.hero h1 span:last-child {
		color: var(--primary);
	}

	.hero-lead {
		max-width: 34rem;
		margin: 1.25rem auto 0;
		padding-inline: 0.35rem;
		color: #b9ccd2;
		font-size: clamp(1rem, 1.8vw, 1.125rem);
		line-height: 1.6;
		text-wrap: pretty;
	}

	.actions {
		display: flex;
		flex-wrap: wrap;
		justify-content: center;
		gap: 0.65rem;
		margin-top: 1.6rem;
	}

	.secondary-action {
		display: inline-flex;
		min-height: 3rem;
		align-items: center;
		justify-content: center;
		gap: 0.5rem;
		padding-inline: 1.5rem;
		border: 1px solid #3c545e;
		border-radius: 999px;
		background: #16262e;
		font-size: 0.875rem;
		font-weight: 600;
		transition: background-color 150ms ease;
	}

	.secondary-action:hover {
		background: #233944;
	}

	.hero-preview {
		max-width: 57rem;
		margin: clamp(1.6rem, 3.8vw, 2.85rem) auto 0;
		overflow: hidden;
		border: 1px solid #48616b;
		border-radius: clamp(0.625rem, 1.5vw, 0.95rem);
		background: var(--background);
		box-shadow: 0 22px 54px #05090c9c;
	}

	.hero-preview img {
		display: block;
		width: 100%;
		height: auto;
	}

	.feature-section {
		margin-top: clamp(4rem, 8vw, 7.5rem);
	}

	.feature-section h2,
	.showcase > h2 {
		text-align: center;
	}

	.feature-grid {
		display: grid;
		grid-template-columns: repeat(4, minmax(0, 1fr));
		gap: 0.8rem;
		margin-top: clamp(1.6rem, 4vw, 2.7rem);
	}

	.feature {
		padding: 1.25rem;
		border: 1px solid var(--border);
		border-radius: 0.85rem;
		background: linear-gradient(150deg, #16232b, #111a21 85%);
	}

	.feature-icon {
		display: grid;
		width: 2.25rem;
		height: 2.25rem;
		place-items: center;
		border: 1px solid #2c4d4d;
		border-radius: 0.55rem;
		background: #1a3538;
		color: var(--primary);
	}

	.feature h3 {
		margin-top: 0.9rem;
		font-size: 1rem;
		font-weight: 650;
		line-height: 1.3;
	}

	.feature p {
		margin-top: 0.5rem;
		color: var(--muted-foreground);
		font-size: 0.91rem;
		line-height: 1.55;
	}

	.showcase {
		margin-top: clamp(4.75rem, 9.5vw, 8.5rem);
	}

	.showcase > h2 {
		margin-bottom: clamp(2.1rem, 5vw, 4rem);
	}

	.showcase-row {
		display: grid;
		grid-template-columns: minmax(0, 0.87fr) minmax(0, 1.13fr);
		align-items: center;
		gap: clamp(2.25rem, 7vw, 6rem);
	}

	.showcase-row + .showcase-row {
		margin-top: clamp(2.25rem, 5vw, 4rem);
		padding-top: clamp(2.25rem, 5vw, 4rem);
		border-top: 1px solid var(--border);
	}

	.showcase-row.reverse {
		grid-template-columns: minmax(0, 1.13fr) minmax(0, 0.87fr);
	}

	.showcase-row.reverse .showcase-art {
		grid-column: 1;
		grid-row: 1;
	}

	.showcase-copy h3 {
		margin-top: 0.7rem;
		font-size: clamp(1.55rem, 3vw, 2.125rem);
		font-weight: 700;
		line-height: 1.15;
		letter-spacing: -0.04em;
	}

	.showcase-copy p {
		max-width: 27rem;
		margin-top: 0.75rem;
		color: var(--muted-foreground);
		line-height: 1.65;
	}

	.text-links {
		display: flex;
		flex-wrap: wrap;
		gap: 0 1.25rem;
	}

	.text-link {
		display: inline-flex;
		align-items: center;
		gap: 0.45rem;
		min-height: 2.75rem;
		margin-top: 0.65rem;
		color: var(--primary);
		font-size: 0.9rem;
		font-weight: 650;
		text-underline-offset: 0.26em;
	}

	.text-link:hover {
		text-decoration: underline;
	}

	.showcase-art {
		overflow: hidden;
		border: 1px solid var(--border);
		border-radius: 1.15rem;
	}

	.activity-art {
		padding: clamp(0.85rem, 3vw, 1.8rem);
		background: radial-gradient(ellipse at 83% 34%, #3c3730, transparent 80%), #20252c;
	}

	.activity-art img {
		width: 100%;
		height: auto;
		border: 1px solid #53636a;
		border-radius: 0.65rem;
		box-shadow: 0 10px 30px #05090c70;
	}

	.private-art {
		display: flex;
		aspect-ratio: 1.65;
		justify-content: center;
		align-items: start;
		padding-top: clamp(1.25rem, 3.6vw, 2.3rem);
		background: radial-gradient(ellipse at 52% 69%, #274951, transparent 75%), #15272f;
	}

	.private-art img {
		width: min(55%, 15.75rem);
		height: auto;
		border: 1px solid #607a86;
		border-radius: 1.1rem 1.1rem 0 0;
		box-shadow: 0 8px 36px #05090c9e;
	}

	.code-art {
		display: grid;
		min-height: 16rem;
		align-content: center;
		padding: clamp(0.85rem, 2.8vw, 1.75rem);
		background: radial-gradient(ellipse at 78% 85%, #233b39, transparent 82%), #14242b;
	}

	.code-art :global(figure) {
		margin-top: 0;
		box-shadow: 0 8px 26px #05090c52;
	}

	.sdk-art {
		background: radial-gradient(ellipse at 10% 0%, #2d3f53, transparent 83%), #15212b;
	}

	.download {
		margin-top: clamp(4rem, 8vw, 7.5rem);
		padding: clamp(2.5rem, 6vw, 4.25rem) 1.25rem;
		border: 1px solid var(--border);
		border-radius: 1.35rem;
		background:
			radial-gradient(ellipse at 50% 0%, #1c353a, transparent 75%),
			linear-gradient(125deg, #14232c, #111c25);
		text-align: center;
	}

	.download p {
		margin-top: 0.8rem;
		color: var(--muted-foreground);
		text-wrap: pretty;
	}

	@media (max-width: 56rem) {
		.feature-grid {
			grid-template-columns: repeat(2, minmax(0, 1fr));
		}

		.showcase-row,
		.showcase-row.reverse {
			gap: 1.75rem;
		}
	}

	@media (max-width: 44rem) {
		.showcase-row,
		.showcase-row.reverse {
			grid-template-columns: minmax(0, 1fr);
			gap: 1.25rem;
		}

		.showcase-row.reverse .showcase-art {
			grid-column: auto;
			grid-row: auto;
		}
	}

	@media (max-width: 38rem) {
		.hero {
			border-radius: 1.2rem;
		}

		.actions :global(a) {
			padding-inline: 0.75rem;
		}

		.feature {
			padding: 1rem;
		}

		.code-art {
			min-height: auto;
			padding: 0.7rem;
		}

		.code-art :global(pre) {
			padding-inline: 0.65rem;
			font-size: 0.75rem;
		}
	}

	@media (max-width: 30rem) {
		/* Frame the Lobby pane on phones by cropping the desktop sidebars. */
		.hero-preview img {
			width: 173%;
			max-width: none;
			margin-left: -73%;
		}
	}

	@media (max-width: 27rem) {
		.feature-grid {
			grid-template-columns: minmax(0, 1fr);
		}

		.feature {
			display: grid;
			grid-template-columns: auto minmax(0, 1fr);
			align-items: start;
			column-gap: 0.75rem;
		}

		.feature-icon {
			grid-row: span 2;
		}

		.feature h3 {
			margin-top: 0;
		}

		.feature p {
			grid-column: 2;
			margin-top: 0.3rem;
		}
	}
</style>
