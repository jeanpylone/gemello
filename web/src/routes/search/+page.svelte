<script lang="ts">
	import { page } from '$app/state';
	import { api, type SearchHit, type TagOn } from '#lib/api.ts';
	import { ago, bytes } from '#lib/format.ts';
	import { t } from '#lib/i18n.svelte.ts';
	import PathLabel from '#lib/components/PathLabel.svelte';
	import TagPicker from '#lib/components/TagPicker.svelte';

	const q = $derived(page.url.searchParams.get('q') ?? '');
	let hits = $state<SearchHit[] | null>(null);
	let error = $state<string | null>(null);
	/** Tags of the hits, fetched together. */
	let on = $state<Record<string, TagOn[]> | null>(null);

	$effect(() => {
		hits = null;
		on = null;
		api
			.search(q)
			.then((h) => {
				hits = h;
				return api.tagsOf(h.map((x) => x.entry_id));
			})
			.then((m) => (on = m))
			.catch((e: Error) => (error = e.message));
	});
</script>

<svelte:head><title>{t('search.title')} · Gemello</title></svelte:head>

<h1>{t('search.title')}</h1>
<p class="sub">{t('search.intro', { q })}</p>

{#if error}<p class="error">{error}</p>{/if}
{#if hits}
	<div class="card list">
		{#each hits as h (h.entry_id)}
			<div class="hit">
				<span class="icon" aria-hidden="true">{h.is_dir ? '📁' : '📄'}</span>
				<span class="grow"><PathLabel path={h.path} online={h.online} /></span>
				{#if h.remote}<span class="badge acc">{t('search.remote')}</span>{/if}
				{#if !h.online && !h.remote}<span
						class="badge"
						title={h.seen ? t('sources.seen', { when: ago(h.seen) }) : ''}
						>🔌 {h.seen
							? t('search.unplugged_seen', { when: ago(h.seen) })
							: t('search.unplugged')}</span
					>{/if}
				{#if h.copies > 0}<span class="badge dup">{t('search.copies', { n: h.copies + 1 })}</span
					>{/if}
				{#if on}<TagPicker entries={[h.entry_id]} on={on[String(h.entry_id)] ?? []} />{/if}
				<span class="num size">{bytes(h.size)}</span>
			</div>
		{:else}
			<p class="empty">{t('search.none')}</p>
		{/each}
	</div>
	{#if hits.length >= 200}<p class="sub">{t('search.limit', { n: 200 })}</p>{/if}
{:else if !error}
	<p class="sub">{t('search.searching')}</p>
{/if}

<style>
	.list {
		padding: 4px 0;
	}
	.hit {
		display: flex;
		align-items: center;
		gap: 10px;
		padding: 6px 16px;
		border-bottom: 1px solid var(--border);
		min-width: 0;
	}
	.hit:last-child {
		border-bottom: none;
	}
	.grow {
		flex: 1;
		min-width: 0;
		color: inherit;
	}
	.size {
		color: var(--muted);
		font-size: 12.5px;
		white-space: nowrap;
	}
</style>
