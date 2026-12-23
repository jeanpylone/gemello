<script lang="ts">
	import '../app.css';
	import favicon from '#lib/assets/favicon.svg';
	import { page } from '$app/state';
	import { goto } from '$app/navigation';
	import { api } from '#lib/api.ts';
	import type { LayoutProps } from './$types';

	let { children }: LayoutProps = $props();

	const nav = [
		{ href: '/', label: 'Overview' },
		{ href: '/map', label: 'Duplication map' },
		{ href: '/twins', label: 'Twin folders' },
		{ href: '/dupes', label: 'Duplicate files' },
		{ href: '/plans', label: 'Plans' },
		{ href: '/nodes', label: 'Nodes' },
		{ href: '/system', label: 'System' }
	];

	let q = $state('');
	function search(e: SubmitEvent) {
		e.preventDefault();
		if (q.trim().length >= 2) goto(`/search?q=${encodeURIComponent(q.trim())}`);
	}

	// Dot on "System" when the daemon announces an update.
	let updateAvailable = $state(false);
	$effect(() => {
		const poll = () =>
			api
				.system()
				.then((s) => (updateAvailable = s.supervised && s.available !== null))
				.catch(() => {});
		poll();
		const t = setInterval(poll, 60_000);
		return () => clearInterval(t);
	});
	const active = (href: string) =>
		href === '/' ? page.url.pathname === '/' : page.url.pathname.startsWith(href);
</script>

<svelte:head>
	<link rel="icon" href={favicon} />
</svelte:head>

<div class="shell">
	<header>
		<a class="brand" href="/">
			<svg viewBox="0 0 32 32" width="22" height="22" aria-hidden="true">
				<path d="M9 27V15M9 15c-4 0-6-3-6-6 3 0 6 2 6 6Zm0 0c4 0 6-3 6-6-3 0-6 2-6 6Z" />
				<path d="M23 27V15m0 0c-4 0-6-3-6-6 3 0 6 2 6 6Zm0 0c4 0 6-3 6-6-3 0-6 2-6 6Z" />
				<path d="M4 27h24" />
			</svg>
			Gemello
		</a>
		<nav>
			{#each nav as n (n.href)}
				<a href={n.href} class={{ active: active(n.href) }}
					>{n.label}{#if n.href === '/system' && updateAvailable}<span
							class="dot"
							title="Update available"
						></span>{/if}</a
				>
			{/each}
		</nav>
		<form class="search" onsubmit={search} role="search">
			<input
				type="search"
				bind:value={q}
				placeholder="Search files and folders…"
				aria-label="Search"
			/>
		</form>
	</header>
	<main>
		{@render children()}
	</main>
</div>

<style>
	.shell {
		min-height: 100vh;
	}
	header {
		display: flex;
		align-items: center;
		gap: 32px;
		padding: 0 24px;
		height: 56px;
		background: var(--surface);
		border-bottom: 1px solid var(--border);
		position: sticky;
		top: 0;
		z-index: 10;
	}
	.brand {
		display: flex;
		align-items: center;
		gap: 8px;
		font-weight: 700;
		font-size: 16px;
		color: var(--text);
	}
	.brand svg {
		fill: none;
		stroke: var(--accent);
		stroke-width: 2;
		stroke-linecap: round;
		stroke-linejoin: round;
	}
	nav {
		display: flex;
		gap: 4px;
		overflow-x: auto;
	}
	nav a {
		color: var(--muted);
		padding: 6px 12px;
		border-radius: 8px;
		white-space: nowrap;
	}
	nav a:hover {
		color: var(--text);
		background: var(--surface-2);
	}
	nav a.active {
		color: var(--accent);
		background: var(--accent-soft);
		font-weight: 600;
	}
	.search {
		margin-left: auto;
	}
	.search input {
		width: 220px;
		padding: 5px 12px;
		border-radius: 99px;
		background: var(--surface-2);
		border-color: transparent;
	}
	.search input:focus {
		outline: none;
		border-color: var(--accent);
		background: var(--surface);
	}
	@media (max-width: 1100px) {
		.search {
			display: none;
		}
	}
	.dot {
		display: inline-block;
		width: 7px;
		height: 7px;
		margin-left: 6px;
		border-radius: 50%;
		background: var(--dup);
		vertical-align: 2px;
	}
	main {
		max-width: 1200px;
		margin: 0 auto;
		padding: 28px 24px 64px;
	}
	@media (max-width: 640px) {
		header {
			gap: 12px;
			padding: 0 16px;
		}
		main {
			padding: 20px 16px 48px;
		}
	}
</style>
