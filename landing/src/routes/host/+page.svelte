<script lang="ts">
	import SiteHeader from '#lib/components/SiteHeader.svelte';
	import CodeBlock from '#lib/components/CodeBlock.svelte';
	import DocsToc from '#lib/components/DocsToc.svelte';
	import SiteFooter from '#lib/components/SiteFooter.svelte';
	import Download from '@lucide/svelte/icons/download';
	import FileCog from '@lucide/svelte/icons/file-cog';
	import Seo from '#lib/components/Seo.svelte';

	const repo = 'https://github.com/WardPearce/korero';
	const deploymentGuide = `${repo}/blob/main/docs/deployment.md`;

	const toc = [
		{ id: 'quick', label: 'Quick deploy' },
		{ id: 'before', label: 'Requirements' },
		{ id: 'docker', label: 'Docker' },
		{ id: 'binary', label: 'Binary' },
		{ id: 'first-owner', label: 'Claim the server' },
		{ id: 'configure', label: 'Configure' },
		{ id: 'tls', label: 'TLS and proxies' },
		{ id: 'update', label: 'Update' },
		{ id: 'backup', label: 'Back up and restore' },
		{ id: 'troubleshoot', label: 'Troubleshoot' },
		{ id: 'build', label: 'Build from source' }
	];

	const ports = [
		['8443', 'TCP', 'HTTPS and WebSocket signalling'],
		['8444', 'UDP', 'WebRTC media'],
		['8444', 'TCP', 'WebRTC media fallback']
	];

	const settings = [
		['server.name', 'Display name.'],
		[
			'server.registration',
			'<code>open</code> (default), <code>invitation</code>, <code>admin</code> or <code>disabled</code>.'
		],
		['server.password', 'Shared password for sign-in and registration. Empty by default.'],
		[
			'server.public_addresses',
			'Public IPs or hostnames for signalling. Added to the certificate.'
		],
		['server.max_users', 'Concurrent users. Default 128.'],
		['media.announced_address', 'Public IP or hostname for media.'],
		['media.workers', '1–32, default 1. Each extra worker uses the next port after 8444.'],
		['media.target_audio_bitrate', '32–128 kbit/s, default 64.'],
		['messaging.persistence', 'Store message history. Default on.'],
		['messaging.retention_hours', 'Up to one year. Default one week.'],
		[
			'remote-account-host.registration',
			'Allow encrypted hosted accounts: <code>open</code> or <code>closed</code> (default).'
		],
		['authentication.refresh_seconds', 'Device sign-in lifetime. Default 90 days.']
	];
</script>

<Seo
	title="Host a Kōrero server: Docker and binary"
	description="Run a Kōrero voice server with Docker Compose or the standalone Linux binary, then claim it, configure it, update it and back it up."
	type="article"
/>

<SiteHeader />

<section class="host-hero border-b border-border">
	<div class="mx-auto max-w-7xl px-6 py-16 lg:py-20">
		<h1 class="max-w-3xl text-4xl leading-[1.05] font-semibold sm:text-5xl">
			Host a Kōrero server
		</h1>
		<div class="mt-8 flex flex-wrap gap-3">
			<a
				href="{repo}/releases/latest"
				target="_blank"
				rel="noopener noreferrer"
				class="hero-button primary"
			>
				<Download size={16} /> Latest release
			</a>
			<a
				href="{repo}/blob/main/backend/server.example.toml"
				target="_blank"
				rel="noopener noreferrer"
				class="hero-button"
			>
				<FileCog size={16} /> Example configuration
			</a>
		</div>
	</div>
</section>

<div class="mx-auto grid max-w-7xl gap-12 px-6 py-16 lg:grid-cols-[15rem_minmax(0,1fr)]">
	<DocsToc items={toc} source={{ href: deploymentGuide, label: 'Full deployment guide' }} />

	<main id="main" class="docs host-docs max-w-[48rem] min-w-0">
		<h2 id="quick"><a href="#quick" class="heading-link">Quick deploy</a></h2>
		<p>Installs with Docker or systemd. Run again to update.</p>
		<CodeBlock
			lang="bash"
			code="curl -fsSL https://raw.githubusercontent.com/WardPearce/korero/main/scripts/install.sh | sudo bash"
		/>
		<p>
			Append <code>-s -- --dry-run</code> to preview without changes, or
			<a href="{repo}/blob/main/scripts/install.sh" target="_blank" rel="noopener noreferrer">
				read the script
			</a>.
		</p>

		<h2 id="before"><a href="#before" class="heading-link">Requirements</a></h2>
		<ul>
			<li>A Linux host reachable by clients.</li>
			<li>A local filesystem for the data directory (no network shares; SQLite needs locking).</li>
			<li>One server per data directory, under its own system user.</li>
		</ul>
		<p>Open and, behind NAT, forward:</p>
		<div class="table-wrap">
			<table>
				<thead><tr><th>Port</th><th>Protocol</th><th>Purpose</th></tr></thead>
				<tbody>
					{#each ports as [port, proto, purpose] (port + proto)}
						<tr><td><code>{port}</code></td><td>{proto}</td><td>{purpose}</td></tr>
					{/each}
				</tbody>
			</table>
		</div>
		<p>
			For internet clients, set <code>media.announced_address</code> (or
			<code>VOICE_MEDIA_ANNOUNCED_ADDRESS</code>) to your public address. Behind CGNAT, use IPv6 or
			a VPN.
		</p>

		<h2 id="docker"><a href="#docker" class="heading-link">Docker</a></h2>
		<p>
			AMD64 and ARM64. Put TOML in <code>VOICE_CONFIG</code>; every setting is optional.
		</p>
		<CodeBlock
			lang="yaml"
			label="compose.yaml"
			code={`services:
  voice-server:
    image: wardpearce/korero-server:latest
    restart: unless-stopped
    ports:
      - "8443:8443/tcp"
      - "8444:8444/udp"
      - "8444:8444/tcp"
    volumes:
      - voice-data:/data
    environment:
      VOICE_DATA_DIR: /data
      VOICE_CONFIG: |
        [server]
        name = "My Kōrero server"
        registration = "invitation"
        password = ""
        public_addresses = ["203.0.113.10"]
        [media]
        announced_address = "203.0.113.10"
volumes:
  voice-data:`}
		/>
		<p class="note">
			Inline TOML must start with a section header or comment and contain no blank lines.
		</p>
		<CodeBlock
			lang="bash"
			code={`docker compose up -d
docker compose logs voice-server`}
		/>
		<p>
			Bind mounts must be owned by UID/GID 10001. For IPv6, enable it on the Docker network and set
			<code>media.announced_ipv6</code>.
		</p>

		<h2 id="binary"><a href="#binary" class="heading-link">Binary</a></h2>
		<p>Requires glibc, libstdc++ and OpenSSL 3.5.9+.</p>
		<ol class="steps">
			<li>
				Download the binary and <code>SHA256SUMS</code> from the
				<a href="{repo}/releases/latest" target="_blank" rel="noopener noreferrer">
					latest release
				</a>, then verify.
				<CodeBlock lang="bash" code="sha256sum --ignore-missing -c SHA256SUMS" />
			</li>
			<li>
				Install it and create a system user.
				<CodeBlock
					lang="bash"
					code={`sudo install -m 0755 voice-server-linux-amd64 /usr/local/bin/voice-server
sudo useradd --system --home /var/lib/korero --create-home --shell /usr/sbin/nologin korero`}
				/>
			</li>
			<li>
				Create <code>/etc/systemd/system/korero.service</code>.
				<CodeBlock
					lang="ini"
					label="korero.service"
					code={`[Unit]
Description=Kōrero voice server
After=network-online.target
Wants=network-online.target

[Service]
User=korero
ExecStart=/usr/local/bin/voice-server --data-dir /var/lib/korero
Restart=on-failure
Environment=VOICE_MEDIA_ANNOUNCED_ADDRESS=203.0.113.10
NoNewPrivileges=true
PrivateTmp=true
ProtectHome=true
ProtectSystem=full

[Install]
WantedBy=multi-user.target`}
				/>
			</li>
			<li>
				Start it.
				<CodeBlock
					lang="bash"
					code={`sudo systemctl daemon-reload
sudo systemctl enable --now korero
journalctl -u korero`}
				/>
			</li>
		</ol>

		<h2 id="first-owner"><a href="#first-owner" class="heading-link">Claim the server</a></h2>
		<p>The first start logs the address, TLS fingerprint and a one-time setup token.</p>
		<ol class="steps">
			<li>In Kōrero, choose <strong>Connect to server</strong>.</li>
			<li>Enter the address (the <code>Public</code> one, if set) and check the fingerprint.</li>
			<li>Enter the setup token.</li>
		</ol>
		<p class="note">
			The token lasts 15 minutes and anyone holding it can claim the server. Treat logs as sensitive
			until used.
		</p>
		<p>To issue a new token:</p>
		<CodeBlock
			lang="bash"
			code={`# Docker
docker compose stop voice-server
docker compose run --rm --no-deps voice-server admin setup-token --yes
docker compose up -d

# Binary
sudo systemctl stop korero
sudo -u korero voice-server --data-dir /var/lib/korero admin setup-token --yes
sudo systemctl start korero`}
		/>

		<h2 id="configure"><a href="#configure" class="heading-link">Configure</a></h2>
		<p>
			Docker reads <code>VOICE_CONFIG</code>; the binary reads <code>server.toml</code> in its data
			directory. Restart to apply. All options are in
			<a
				href="{repo}/blob/main/backend/server.example.toml"
				target="_blank"
				rel="noopener noreferrer"
			>
				server.example.toml
			</a>.
		</p>
		<p>
			Environment variables <code>VOICE_&lt;SECTION&gt;_&lt;KEY&gt;</code> (dashes as underscores, values
			as JSON) override TOML.
		</p>
		<CodeBlock
			lang="bash"
			code={`# Docker
docker compose run --rm voice-server config validate

# Binary
sudo -u korero voice-server --data-dir /var/lib/korero config validate`}
		/>
		<div class="table-wrap">
			<table>
				<thead><tr><th class="w-[45%]">Setting</th><th>Description</th></tr></thead>
				<tbody>
					{#each settings as [key, description] (key)}
						<tr>
							<td><code>{key}</code></td>
							<!-- eslint-disable-next-line svelte/no-at-html-tags -- static strings defined above -->
							<td>{@html description}</td>
						</tr>
					{/each}
				</tbody>
			</table>
		</div>

		<h2 id="tls"><a href="#tls" class="heading-link">TLS and proxies</a></h2>
		<p>
			Clients pin the server's public key, so no domain or CA is needed. Set <code>tls.mode</code>:
		</p>
		<dl class="options">
			<div>
				<dt><code>self-signed</code></dt>
				<dd>Default. Generated and renewed automatically.</dd>
			</div>
			<div>
				<dt><code>manual</code></dt>
				<dd>
					PEM files from <code>tls.certificate</code> and <code>tls.private_key</code> (key readable only
					by the server user).
				</dd>
			</div>
			<div>
				<dt><code>proxy</code></dt>
				<dd>
					Proxy terminates TLS. List it in <code>server.trusted_proxies</code>, bind the server
					privately and forward WebSocket upgrades.
				</dd>
			</div>
		</dl>
		<p class="note">Proxies carry signalling only; clients must reach the media port directly.</p>

		<h2 id="update"><a href="#update" class="heading-link">Update</a></h2>
		<p>Back up first. Migrations run on start.</p>
		<CodeBlock
			lang="bash"
			code={`# Docker
docker compose pull
docker compose up -d

# Binary: download and verify the new release first
sudo systemctl stop korero
sudo install -m 0755 voice-server-linux-amd64 /usr/local/bin/voice-server
sudo systemctl start korero`}
		/>
		<p>
			Check the <a href="{repo}/releases" target="_blank" rel="noopener noreferrer">
				release notes
			</a>.
		</p>

		<h2 id="backup"><a href="#backup" class="heading-link">Back up and restore</a></h2>
		<p>Backups contain keys and configuration; keep them private.</p>
		<CodeBlock
			lang="bash"
			code={`# Docker: the backups directory must be owned by UID 10001
docker compose stop voice-server
mkdir -p backups && sudo chown 10001:10001 backups
docker compose run --rm --no-deps -v "$PWD/backups:/backups" voice-server \\
  backup --output /backups/korero-$(date +%F)
docker compose up -d

# Binary
sudo systemctl stop korero
sudo install -d -o korero -g korero -m 0700 /var/backups/korero
sudo -u korero voice-server --data-dir /var/lib/korero backup --output /var/backups/korero/$(date +%F)
sudo systemctl start korero`}
		/>
		<p>
			Wait for <code>BACKUP_COMPLETE</code>. To restore, stop the server, copy the backup into an
			owner-only directory and use it as the data directory. Restores can bring back revoked
			devices.
		</p>

		<h2 id="troubleshoot"><a href="#troubleshoot" class="heading-link">Troubleshoot</a></h2>
		<dl class="options">
			<div>
				<dt>No audio</dt>
				<dd>
					Check port 8444 UDP/TCP is open and <code>media.announced_address</code> is correct.
				</dd>
			</div>
			<div>
				<dt>Fingerprint changed</dt>
				<dd>
					Stop and find out why. A new data directory, foreign backup or
					<code>identity rotate</code> changes it; <code>voice-server identity fingerprint</code>
					prints it.
				</dd>
			</div>
			<div>
				<dt>Won't start after config change</dt>
				<dd>Run <code>config validate</code>. Environment variables override TOML.</dd>
			</div>
			<div>
				<dt>Permission denied</dt>
				<dd>Data directory must be owned by <code>korero</code> (binary) or UID 10001 (Docker).</dd>
			</div>
		</dl>

		<h2 id="build"><a href="#build" class="heading-link">Build from source</a></h2>
		<p>Requires Bun 1.5.0 and OpenSSL 3.5.9+ headers. On Debian 13:</p>
		<CodeBlock
			lang="bash"
			code={`sudo apt-get install build-essential ca-certificates libssl-dev meson ninja-build pkg-config
cd backend
bun install --frozen-lockfile --ignore-scripts
bun run build`}
		/>
	</main>
</div>

<SiteFooter />

<style>
	.host-hero {
		background: var(--muted);
	}
	.hero-button {
		display: inline-flex;
		align-items: center;
		gap: 0.5rem;
		border: 1px solid var(--border);
		border-radius: 9px;
		background: var(--card);
		padding: 0.6rem 1rem;
		font-size: 0.9rem;
		font-weight: 500;
		transition: border-color 0.15s ease;
	}
	.hero-button:hover {
		border-color: var(--input);
	}
	.hero-button.primary {
		border-color: var(--primary);
		background: var(--primary);
		color: var(--primary-foreground);
	}
	.hero-button.primary:hover {
		filter: brightness(1.08);
	}

	.host-docs > h2:first-child {
		margin-top: 0;
		padding-top: 0;
		border-top: 0;
	}
	.host-docs > p,
	.host-docs > ul {
		margin-top: 1rem;
	}
	.host-docs :global(.heading-link) {
		color: inherit;
	}
	.host-docs :global(.heading-link:hover) {
		text-decoration: none;
	}
	.host-docs :global(.heading-link)::after {
		content: '#';
		margin-left: 0.5rem;
		opacity: 0;
		color: var(--input);
		font-weight: 400;
		transition: opacity 0.15s ease;
	}
	.host-docs :global(.heading-link:hover)::after,
	.host-docs :global(.heading-link:focus-visible)::after {
		opacity: 1;
	}

	.steps {
		counter-reset: step;
		margin-top: 1rem;
		padding-left: 0;
		list-style: none;
	}
	.steps > li {
		position: relative;
		counter-increment: step;
		margin-top: 1.25rem;
		padding-left: 2.5rem;
	}
	.steps > li::before {
		content: counter(step);
		position: absolute;
		top: 0;
		left: 0;
		display: grid;
		place-items: center;
		width: 1.75rem;
		height: 1.75rem;
		border: 1px solid var(--border);
		border-radius: 999px;
		background: var(--card);
		color: var(--primary);
		font-size: 0.8125rem;
		font-weight: 600;
		font-variant-numeric: tabular-nums;
	}

	.note {
		border-left: 2px solid var(--primary);
		padding: 0.15rem 0 0.15rem 1rem !important;
		color: var(--muted-foreground);
		font-size: 0.9375rem;
	}

	.options {
		display: grid;
		gap: 0.75rem;
		margin: 1rem 0 0;
		border: 1px solid var(--border);
		border-radius: 12px;
		background: color-mix(in srgb, var(--card) 45%, transparent);
		padding: 1.1rem 1.25rem;
		font-size: 0.9375rem;
	}
	.options dt {
		font-weight: 600;
	}
	.options dd {
		margin: 0.15rem 0 0;
		color: var(--muted-foreground);
	}

	.table-wrap {
		margin-top: 1.25rem;
		overflow-x: auto;
		border: 1px solid var(--border);
		border-radius: 12px;
		background: color-mix(in srgb, var(--card) 55%, transparent);
	}
	.table-wrap table {
		padding-left: 0;
	}
	.table-wrap tbody tr:last-child td {
		border-bottom: 0;
	}
</style>
