<script lang="ts" generics="T">
	import type { Snippet } from 'svelte';
	import type { Page } from '#lib/api.ts';
	import { bytes, count } from '#lib/format.ts';
	import { page } from '$app/state';
	import { t, th, type Key } from '#lib/i18n.svelte.ts';

	type Props = {
		load: (p: { min_size: number; offset: number; limit: number }) => Promise<Page<T>>;
		item: Snippet<[T]>;
		/** Plural message for the group count, e.g. "{n} groups of files". */
		countKey: Key;
		defaultMin: number;
		note?: string;
	};
	let { load, item, countKey, defaultMin, note }: Props = $props();

	/** Size thresholds: `n` `unit` (no `n`: any size). */
	const SIZES: { value: number; n?: number; unit?: string }[] = [
		{ value: 1 },
		{ value: 1 << 20, n: 1, unit: 'MiB' },
		{ value: 10 << 20, n: 10, unit: 'MiB' },
		{ value: 100 << 20, n: 100, unit: 'MiB' },
		{ value: 1 << 30, n: 1, unit: 'GiB' }
	];
	const PAGE = 50;

	// svelte-ignore state_referenced_locally
	let minSize = $state(Number(page.url.searchParams.get('min')) || defaultMin);
	/** Groups hidden by the size filter (to say so instead of "nothing"). */
	let hidden = $state(0);
	let items = $state<T[]>([]);
	let total = $state(0);
	let reclaimable = $state(0);
	let loading = $state(false);
	let error = $state<string | null>(null);

	async function fetchPage(reset: boolean) {
		loading = true;
		error = null;
		try {
			const p = await load({ min_size: minSize, offset: reset ? 0 : items.length, limit: PAGE });
			items = reset ? p.items : [...items, ...p.items];
			total = p.total;
			reclaimable = p.reclaimable;
			hidden = 0;
			if (reset && minSize > 1) {
				const all = await load({ min_size: 1, offset: 0, limit: 1 });
				hidden = all.total - p.total;
			}
		} catch (e) {
			error = (e as Error).message;
		} finally {
			loading = false;
		}
	}

	$effect(() => {
		void minSize;
		fetchPage(true);
	});
</script>

<div class="bar">
	<span class="num">
		{@html th(countKey, { n: total })} ·
		<span class="dup">{@html th('groups.reclaimable', { size: bytes(reclaimable) })}</span>
	</span>
	<label>
		{t('groups.size')}
		<select bind:value={minSize}>
			{#each SIZES as s (s.value)}<option value={s.value}
					>{s.n
						? t('groups.at_least', { size: `${count(s.n)} ${s.unit}` })
						: t('groups.any_size')}</option
				>{/each}
		</select>
	</label>
</div>
{#if note}<p class="note">{note}</p>{/if}

{#if error}
	<p class="error">{error}</p>
{/if}
<div class="list">
	{#each items as g, i (i)}
		{@render item(g)}
	{:else}
		{#if !loading && hidden === 0}<p class="card empty">{t('groups.nothing')}</p>{/if}
	{/each}
</div>
{#if hidden > 0}
	<p class="hidden-note">
		{t('groups.hidden', { n: hidden })}
		<button onclick={() => (minSize = 1)}>{t('groups.show_all')}</button>
	</p>
{/if}
{#if items.length < total}
	<div class="more">
		<button onclick={() => fetchPage(false)} disabled={loading}>
			{loading
				? t('common.loading')
				: t('groups.show_more', { n: Math.min(PAGE, total - items.length) })}
		</button>
	</div>
{/if}

<style>
	.bar {
		display: flex;
		flex-wrap: wrap;
		justify-content: space-between;
		align-items: center;
		gap: 12px;
		margin-bottom: 12px;
	}
	.dup {
		color: var(--dup);
	}
	label {
		color: var(--muted);
		display: flex;
		align-items: center;
		gap: 8px;
	}
	.note {
		color: var(--muted);
		font-size: 12.5px;
		margin: 0 0 12px;
	}
	.list {
		display: grid;
		gap: 12px;
	}
	.hidden-note {
		display: flex;
		align-items: center;
		justify-content: center;
		gap: 12px;
		color: var(--muted);
		margin-top: 12px;
	}
	.more {
		text-align: center;
		margin-top: 16px;
	}
</style>
