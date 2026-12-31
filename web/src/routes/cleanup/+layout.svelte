<script lang="ts">
	import { page } from '$app/state';
	import { t, type Key } from '#lib/i18n.svelte.ts';
	import type { LayoutProps } from './$types';

	let { children }: LayoutProps = $props();

	/** The overview, then one tab per kind of thing to sort. */
	const tabs: { href: string; label: Key }[] = [
		{ href: '/cleanup', label: 'nav.overview' },
		{ href: '/cleanup/all', label: 'triage.all' },
		{ href: '/cleanup/folders', label: 'triage.folders' },
		{ href: '/cleanup/near', label: 'triage.near' },
		{ href: '/cleanup/files', label: 'triage.files' },
		{ href: '/cleanup/photos', label: 'triage.photos' },
		{ href: '/cleanup/versions', label: 'triage.versions' },
		{ href: '/cleanup/big', label: 'triage.big' },
		{ href: '/cleanup/deleted', label: 'triage.deleted' },
		{ href: '/cleanup/empty', label: 'nav.empty' }
	];
</script>

<svelte:head><title>{t('cleanup.title')} · Gemello</title></svelte:head>

<h1>{t('cleanup.title')}</h1>
<nav class="tabs" aria-label={t('cleanup.title')}>
	{#each tabs as x (x.href)}
		<a href={x.href} aria-current={page.url.pathname === x.href ? 'page' : undefined}
			>{t(x.label)}</a
		>
	{/each}
</nav>
{@render children()}

<style>
	h1 {
		margin: 0;
		font-size: 22px;
	}
	.tabs {
		display: flex;
		flex-wrap: wrap;
		gap: 0 4px;
		margin: 8px 0 18px;
		border-bottom: 1px solid var(--border);
	}
	a {
		padding: 8px 12px;
		color: var(--muted);
		border-bottom: 2px solid transparent;
		margin-bottom: -1px;
	}
	a:hover {
		color: var(--text);
	}
	a[aria-current] {
		color: var(--accent);
		font-weight: 600;
		border-bottom-color: var(--accent);
	}
</style>
