<script lang="ts">
	import { page } from '$app/state';
	import { api, type SearchHit } from '#lib/api.ts';
	import { bytes } from '#lib/format.ts';
	import PathLabel from '#lib/components/PathLabel.svelte';

	const q = $derived(page.url.searchParams.get('q') ?? '');
	let hits = $state<SearchHit[] | null>(null);
	let error = $state<string | null>(null);

	$effect(() => {
		hits = null;
		api
			.search(q)
			.then((h) => (hits = h))
			.catch((e: Error) => (error = e.message));
	});
</script>

<svelte:head><title>Search · Gemello</title></svelte:head>

<h1>Search</h1>
<p class="sub">Names containing “{q}”, on every indexed volume and node.</p>

{#if error}<p class="error">{error}</p>{/if}
{#if hits}
	<div class="card list">
		{#each hits as h (h.entry_id)}
			<div class="hit">
				<span class="icon" aria-hidden="true">{h.is_dir ? '📁' : '📄'}</span>
				{#if h.is_dir}
					<a class="grow" href="/map?node={h.entry_id}"
						><PathLabel path={h.path} online={h.online} /></a
					>
				{:else}
					<span class="grow"><PathLabel path={h.path} online={h.online} /></span>
				{/if}
				{#if h.remote}<span class="badge acc">remote</span>{/if}
				{#if h.copies > 0}<span class="badge dup">{h.copies + 1} copies</span>{/if}
				<span class="num size">{bytes(h.size)}</span>
			</div>
		{:else}
			<p class="empty">Nothing found.</p>
		{/each}
	</div>
	{#if hits.length >= 200}<p class="sub">First 200 results.</p>{/if}
{:else if !error}
	<p class="sub">Searching…</p>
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
