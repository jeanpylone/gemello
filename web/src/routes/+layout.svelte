<script lang="ts">
	import '../app.css';
	import favicon from '#lib/assets/favicon.svg';
	import { page } from '$app/state';
	import { api } from '#lib/api.ts';
	import { LANGS, lang, setLang, t, th, type Key, type Lang } from '#lib/i18n.svelte.ts';
	import CommandPalette from '#lib/components/CommandPalette.svelte';
	import ShareRequests from '#lib/components/ShareRequests.svelte';
	import { cart } from '#lib/cart.svelte.ts';
	import { bytes } from '#lib/format.ts';
	import type { LayoutProps } from './$types';

	let { children }: LayoutProps = $props();

	type Link = { href: string; label: Key };
	/** The spaces; each also covers the paths listed in `also`. */
	const nav: (Link & { also?: string[] })[] = [
		{ href: '/', label: 'nav.home' },
		{
			href: '/files',
			label: 'nav.files',
			also: ['/compare', '/have', '/automations']
		},
		{ href: '/library', label: 'nav.library' },
		{ href: '/cleanup', label: 'nav.cleanup', also: ['/integrity'] },
		{
			href: '/folders',
			label: 'nav.settings',
			also: ['/rules', '/tags', '/nodes', '/system']
		}
	];
	const settings: Link[] = [
		{ href: '/folders', label: 'nav.sources' },
		{ href: '/rules', label: 'nav.rules' },
		{ href: '/tags', label: 'nav.tags' },
		{ href: '/nodes', label: 'nav.nodes' },
		{ href: '/system', label: 'nav.system' }
	];
	/** Pages out of the menus, reached from the palette and from other pages. */
	const tools: Link[] = [
		{ href: '/operations', label: 'ops.title' },
		{ href: '/files?view=sizes', label: 'files.tool_sizes' },
		{ href: '/cleanup/folders', label: 'cleanup.folders' },
		{ href: '/cleanup/files', label: 'cleanup.dup' },
		{ href: '/cleanup/photos', label: 'cleanup.photos' },
		{ href: '/cleanup/big', label: 'cleanup.big' },
		{ href: '/cleanup/big?show=folders', label: 'big.folders' },
		{ href: '/cleanup/deleted', label: 'nav.deleted' },
		{ href: '/cleanup/empty', label: 'nav.empty' },
		{ href: '/have', label: 'have.title' },
		{ href: '/automations', label: 'auto.title' },
		{ href: '/integrity', label: 'integrity.title' }
	];
	const allPages: Link[] = [...nav.slice(0, 4), ...tools, ...settings];
	let palette = $state<{ show: () => void } | null>(null);
	// The cart in the header, kept current (other tabs may fill it too).
	$effect(() => {
		if (gate !== 'open') return;
		cart.refresh();
		const timer = setInterval(() => cart.refresh(), 20_000);
		return () => clearInterval(timer);
	});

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
	const under = (href: string) =>
		href === '/' ? page.url.pathname === '/' : page.url.pathname.startsWith(href);
	const active = (n: Link & { also?: string[] }) => [n.href, ...(n.also ?? [])].some(under);
	const inSettings = $derived(settings.some((l) => under(l.href)));
	const mac = typeof navigator !== 'undefined' && /Mac|iP(hone|ad)/.test(navigator.platform);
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
					<a href={n.href} class={{ active: active(n) }}
						>{t(n.label)}{#if n.label === 'nav.settings' && updateAvailable}<span
								class="dot"
								title={t('nav.update_available')}
							></span>{/if}</a
					>
				{/each}
			</nav>
			<button class="pal" onclick={() => palette?.show()}
				>{t('palette.open')} <kbd>{mac ? '⌘' : 'Ctrl'} K</kbd></button
			>
			<a
				class={['cartbtn', cart.count > 0 && 'full', under('/operations') && 'active']}
				href="/operations"
				>{t('ops.title')}{#if cart.count > 0}<span class="num"
						>· {cart.count} · {bytes(cart.bytes)}</span
					>{/if}</a
			>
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
	<main class={{ wide: under('/files') || under('/library') }}>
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
			<ShareRequests />
			{#if inSettings}
				<div class="sub-nav" role="navigation" aria-label={t('nav.settings')}>
					{#each settings as l (l.href)}
						<a href={l.href} class={{ active: under(l.href) }}
							>{t(l.label)}{#if l.href === '/system' && updateAvailable}<span class="dot"
								></span>{/if}</a
						>
					{/each}
				</div>
			{/if}
			{@render children()}
			<CommandPalette bind:this={palette} pages={allPages} />
			<div class="toasts" aria-live="polite">
				{#each cart.toasts as m (m.id)}
					<p class={['toast', m.error && 'err']}>{m.text}</p>
				{/each}
			</div>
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
	.pal {
		margin-inline-start: auto;
		flex: none;
		display: flex;
		gap: 10px;
		align-items: center;
		padding: 5px 8px 5px 12px;
		border-radius: 8px;
		background: var(--surface-2);
		border: 1px solid transparent;
		color: var(--muted);
		font-size: 13px;
		cursor: pointer;
	}
	.pal:hover {
		border-color: var(--border);
	}
	kbd {
		font: 600 11px var(--mono);
		border: 1px solid var(--border);
		border-bottom-width: 2px;
		border-radius: 4px;
		padding: 0 5px;
		background: var(--surface);
	}
	.cartbtn {
		flex: none;
		display: flex;
		gap: 6px;
		padding: 5px 12px;
		border-radius: 8px;
		border: 1px solid var(--border);
		color: var(--muted);
		font-size: 13px;
		white-space: nowrap;
	}
	.cartbtn.full {
		background: var(--accent);
		border-color: var(--accent);
		color: #fff;
		font-weight: 600;
	}
	.cartbtn.active:not(.full) {
		color: var(--accent);
		border-color: var(--accent);
	}
	.toasts {
		position: fixed;
		inset-inline: 0;
		bottom: 20px;
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 8px;
		pointer-events: none;
		z-index: 60;
	}
	.toast {
		margin: 0;
		padding: 9px 16px;
		border-radius: 9px;
		background: var(--text);
		color: var(--surface);
		font-size: 13.5px;
		box-shadow: 0 8px 24px rgb(0 0 0 / 20%);
		max-width: min(560px, calc(100vw - 32px));
	}
	.toast.err {
		background: var(--dup);
		color: #fff;
	}
	.sub-nav {
		display: flex;
		gap: 4px;
		margin: -8px 0 20px;
		border-bottom: 1px solid var(--border);
		overflow: visible;
	}
	.sub-nav a {
		color: var(--muted);
		padding: 8px 12px;
		border-radius: 0;
		border-bottom: 2px solid transparent;
		margin-bottom: -1px;
	}
	.sub-nav a.active {
		color: var(--accent);
		font-weight: 600;
		border-bottom-color: var(--accent);
	}
	@media (max-width: 760px) {
		.pal {
			font-size: 0;
			gap: 0;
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
	/* The explorer uses the whole window. */
	main.wide {
		max-width: none;
		padding: 0;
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
