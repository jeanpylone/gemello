<script lang="ts" generics="T">
	import type { Snippet } from 'svelte';
	import type { Page } from '#lib/api.ts';
	import { bytes, count } from '#lib/format.ts';
	import { page } from '$app/state';

	type Props = {
		load: (p: { min_size: number; offset: number; limit: number }) => Promise<Page<T>>;
		item: Snippet<[T]>;
		noun: string;
		defaultMin: number;
		note?: string;
	};
	let { load, item, noun, defaultMin, note }: Props = $props();

	const SIZES = [
		{ label: 'any size', value: 1 },
		{ label: '≥ 1 MiB', value: 1 << 20 },
		{ label: '≥ 10 MiB', value: 10 << 20 },
		{ label: '≥ 100 MiB', value: 100 << 20 },
		{ label: '≥ 1 GiB', value: 1 << 30 }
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
		<strong>{count(total)}</strong> groups of {noun} ·
		<strong class="dup">{bytes(reclaimable)}</strong> reclaimable
	</span>
	<label>
		Size
		<select bind:value={minSize}>
			{#each SIZES as s (s.value)}<option value={s.value}>{s.label}</option>{/each}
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
		{#if !loading && hidden === 0}<p class="card empty">Nothing found.</p>{/if}
	{/each}
</div>
{#if hidden > 0}
	<p class="hidden-note">
		{count(hidden)} smaller groups are hidden by the size filter.
		<button onclick={() => (minSize = 1)}>Show all sizes</button>
	</p>
{/if}
{#if items.length < total}
	<div class="more">
		<button onclick={() => fetchPage(false)} disabled={loading}>
			{loading ? 'Loading…' : `Show ${Math.min(PAGE, total - items.length)} more`}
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
