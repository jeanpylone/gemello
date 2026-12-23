<script lang="ts">
	import { api, type EmptyDirs } from '#lib/api.ts';
	import { t, th } from '#lib/i18n.svelte.ts';
	import PathLabel from '#lib/components/PathLabel.svelte';

	let data = $state<EmptyDirs | null>(null);
	$effect(() => {
		api.emptyDirs().then((d) => (data = d));
	});
</script>

<svelte:head><title>{t('empty.title')} · Gemello</title></svelte:head>

<h1>{t('empty.title')}</h1>
<p class="sub">{t('empty.intro')}</p>
{#if data}
	<p class="num">{@html th('empty.total', { n: data.total })}</p>
	<div class="card list">
		{#each data.items as d (d.entry_id)}
			<div class="row"><PathLabel path={d.path} online={d.online} /></div>
		{:else}
			<p class="empty">{t('empty.none')}</p>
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
