<script lang="ts">
	import { api, type EmptyDirs } from '#lib/api.ts';
	import { count } from '#lib/format.ts';
	import PathLabel from '#lib/components/PathLabel.svelte';

	let data = $state<EmptyDirs | null>(null);
	$effect(() => {
		api.emptyDirs().then((d) => (data = d));
	});
</script>

<svelte:head><title>Empty folders · Gemello</title></svelte:head>

<h1>Empty folders</h1>
<p class="sub">
	Folders without a single file below them, often left behind by past reorganisations. Only the
	highest one of each branch is listed.
</p>
{#if data}
	<p><strong class="num">{count(data.total)}</strong> empty folders</p>
	<div class="card list">
		{#each data.items as d (d.entry_id)}
			<div class="row"><PathLabel path={d.path} online={d.online} /></div>
		{:else}
			<p class="empty">No empty folder.</p>
		{/each}
	</div>
{/if}

<style>
	.list {
		padding: 4px 0;
	}
	.row {
		padding: 5px 16px;
		border-bottom: 1px solid var(--border);
	}
	.row:last-child {
		border-bottom: none;
	}
</style>
