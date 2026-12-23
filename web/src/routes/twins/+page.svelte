<script lang="ts">
	import { api, type Inclusion, type TwinGroup } from '#lib/api.ts';
	import GroupList from '#lib/components/GroupList.svelte';
	import TwinCard from '#lib/components/TwinCard.svelte';
	import InclusionCard from '#lib/components/InclusionCard.svelte';
	import { page } from '$app/state';
	import { goto } from '$app/navigation';
	import { t, th } from '#lib/i18n.svelte.ts';

	const tab = $derived(page.url.searchParams.get('tab') === 'included' ? 'included' : 'twins');
</script>

<svelte:head><title>{t('twins.title')} · Gemello</title></svelte:head>

<h1>{t('twins.title')}</h1>
<p class="sub">{@html th('twins.intro')}</p>

<div class="tabs" role="tablist">
	<button
		role="tab"
		aria-selected={tab === 'twins'}
		class={{ on: tab === 'twins' }}
		onclick={() => goto('/twins', { replaceState: true })}>{t('twins.tab_twins')}</button
	>
	<button
		role="tab"
		aria-selected={tab === 'included'}
		class={{ on: tab === 'included' }}
		onclick={() => goto('/twins?tab=included', { replaceState: true })}
		>{t('twins.tab_included')}</button
	>
</div>

{#if tab === 'twins'}
	<GroupList
		load={api.twins}
		countKey="groups.count_folders"
		defaultMin={1 << 20}
		note={t('twins.note')}
	>
		{#snippet item(g: TwinGroup)}<TwinCard group={g} />{/snippet}
	</GroupList>
{:else}
	<GroupList
		load={api.inclusions}
		countKey="groups.count_included"
		defaultMin={1 << 20}
		note={t('twins.included_note')}
	>
		{#snippet item(i: Inclusion)}<InclusionCard inc={i} />{/snippet}
	</GroupList>
{/if}

<style>
	.tabs {
		display: inline-flex;
		gap: 2px;
		padding: 3px;
		border-radius: 10px;
		background: var(--surface-2);
		margin-bottom: 16px;
	}
	.tabs button {
		border: none;
		background: transparent;
		padding: 6px 16px;
		border-radius: 8px;
		color: var(--muted);
		font-weight: 600;
	}
	.tabs button.on {
		background: var(--surface);
		color: var(--text);
		box-shadow: var(--shadow);
	}
</style>
