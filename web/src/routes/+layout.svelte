<script lang="ts">
	import '../app.css';
	import favicon from '#lib/assets/favicon.svg';
	import { page } from '$app/state';
	import { goto } from '$app/navigation';
	import { api } from '#lib/api.ts';
	import { LANGS, lang, setLang, t, th, type Key, type Lang } from '#lib/i18n.svelte.ts';
	import type { LayoutProps } from './$types';

	let { children }: LayoutProps = $props();

	const nav: { href: string; label: Key }[] = [
		{ href: '/', label: 'nav.overview' },
		{ href: '/folders', label: 'nav.folders' },
		{ href: '/tree', label: 'nav.tree' },
		{ href: '/map', label: 'nav.map' },
		{ href: '/twins', label: 'nav.twins' },
		{ href: '/dupes', label: 'nav.dupes' },
		{ href: '/similar', label: 'nav.similar' },
		{ href: '/plans', label: 'nav.plans' },
		{ href: '/nodes', label: 'nav.nodes' },
		{ href: '/system', label: 'nav.system' }
	];

	// Hubs reachable from the network ask for their access key.
	let gate = $state<'checking' | 'open' | 'login'>('checking');
	let qtsPort = $state<number | null>(null);
	let key = $state('');
	let loginError = $state<string | null>(null);
	$effect(() => {
		api
			.config()
			.then((c) => {
				qtsPort = c.qts_sso ? c.qts_port : null;
				gate = c.auth_required && !c.authenticated ? 'login' : 'open';
			})
			.catch(() => (gate = 'open'));
	});
	async function login(e: SubmitEvent) {
		e.preventDefault();
		loginError = null;
		try {
			await api.login(key);
			location.reload();
		} catch (err) {
			loginError = (err as Error).message;
		}
	}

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
		{#if gate === 'open'}
			<nav>
				{#each nav as n (n.href)}
					<a href={n.href} class={{ active: active(n.href) }}
						>{t(n.label)}{#if n.href === '/system' && updateAvailable}<span
								class="dot"
								title={t('nav.update_available')}
							></span>{/if}</a
					>
				{/each}
			</nav>
			<form class="search" onsubmit={search} role="search">
				<input
					type="search"
					bind:value={q}
					placeholder={t('search.placeholder')}
					aria-label={t('search.label')}
				/>
			</form>
		{/if}
		<select
			class="lang"
			aria-label={t('lang.label')}
			title={t('lang.label')}
			value={lang()}
			onchange={(e) => setLang(e.currentTarget.value as Lang, true)}
		>
			{#each LANGS as l (l.code)}
				<option value={l.code}>{l.name}</option>
			{/each}
		</select>
	</header>
	<main>
		{#if gate === 'login'}
			<form class="card login" onsubmit={login}>
				<h1>Gemello</h1>
				{#if qtsPort}
					<div class="qts">
						<p class="sub">{t('login.qts_intro')}</p>
						<div class="qts-actions">
							<a
								class="button primary"
								href="{location.protocol}//{location.hostname}:{qtsPort}/"
								target="_blank"
								rel="noopener">{t('login.qts')}</a
							>
							<button type="button" onclick={() => location.reload()}>{t('login.qts_retry')}</button
							>
						</div>
					</div>
					<p class="sub">{t('login.or_key')}</p>
				{:else}
					<p class="sub">{@html th('login.intro')}</p>
				{/if}
				<!-- svelte-ignore a11y_autofocus -->
				<input
					class="mono"
					type="password"
					bind:value={key}
					placeholder={t('login.key')}
					autocomplete="current-password"
					autofocus
				/>
				{#if loginError}<p class="error">{loginError}</p>{/if}
				<button class="primary" disabled={key.trim().length < 8}>{t('login.open')}</button>
			</form>
		{:else if gate === 'open'}
			{@render children()}
		{/if}
	</main>
</div>

<style>
	.shell {
		min-height: 100vh;
	}
	header {
		display: flex;
		align-items: center;
		gap: 20px;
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
		gap: 2px;
		min-width: 0;
		overflow-x: auto;
		scrollbar-width: none;
	}
	nav a {
		color: var(--muted);
		padding: 6px 10px;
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
	.login {
		max-width: 420px;
		margin: 10vh auto 0;
		display: grid;
		gap: 12px;
	}
	.qts {
		display: grid;
		gap: 10px;
		padding-bottom: 12px;
		border-bottom: 1px solid var(--border);
	}
	.qts-actions {
		display: flex;
		gap: 8px;
		flex-wrap: wrap;
	}
	.button {
		display: inline-block;
		padding: 7px 14px;
		border-radius: 8px;
		text-decoration: none;
	}
	.login .primary {
		background: var(--accent);
		border-color: var(--accent);
		color: #fff;
		font-weight: 600;
	}
	.search {
		margin-inline-start: auto;
	}
	.lang {
		width: auto;
		max-width: 8em;
		flex: none;
		padding: 4px 8px;
		font-size: 12.5px;
		background: var(--surface-2);
		border-color: transparent;
		color: var(--muted);
	}
	.search {
		flex: none;
	}
	.search input {
		width: 150px;
		transition: width 0.2s;
		padding: 5px 12px;
		border-radius: 99px;
		background: var(--surface-2);
		border-color: transparent;
	}
	.search input:focus {
		width: 240px;
		outline: none;
		border-color: var(--accent);
		background: var(--surface);
	}
	@media (max-width: 1280px) {
		.search {
			display: none;
		}
	}
	@media (max-width: 1440px) {
		nav a {
			padding: 6px 7px;
		}
		/* The menu scrolls: fade its end so hidden entries are noticed. */
		nav {
			mask-image: linear-gradient(to right, #000 calc(100% - 28px), transparent);
			padding-right: 24px;
		}
		:global([dir='rtl']) nav {
			mask-image: linear-gradient(to left, #000 calc(100% - 28px), transparent);
			padding-right: 0;
			padding-left: 24px;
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
