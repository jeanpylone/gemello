<script lang="ts">
	import { api, type Inclusion, type TwinGroup } from '#lib/api.ts';
	import GroupList from '#lib/components/GroupList.svelte';
	import TwinCard from '#lib/components/TwinCard.svelte';
	import InclusionCard from '#lib/components/InclusionCard.svelte';
	import { page } from '$app/state';
	import { goto } from '$app/navigation';

	const tab = $derived(page.url.searchParams.get('tab') === 'included' ? 'included' : 'twins');
</script>

<svelte:head><title>Twin folders · Gemello</title></svelte:head>

<h1>Twin folders</h1>
<p class="sub">
	Folders holding the same files. <em>Identical</em> copies also share names and layout;
	<em>same content</em> means the files were renamed or reorganised (letters mark each layout).
	<em>Included</em> folders are entirely contained in a bigger one.
</p>

<div class="tabs" role="tablist">
	<button
		role="tab"
		aria-selected={tab === 'twins'}
		class={{ on: tab === 'twins' }}
		onclick={() => goto('/twins', { replaceState: true })}>Twins</button
	>
	<button
		role="tab"
		aria-selected={tab === 'included'}
		class={{ on: tab === 'included' }}
		onclick={() => goto('/twins?tab=included', { replaceState: true })}>Included</button
	>
</div>

{#if tab === 'twins'}
	<GroupList
		load={api.twins}
		noun="folders"
		defaultMin={1 << 20}
		note="Groups can overlap (a folder and its sub-folder may appear in different groups): plans compute the exact savings."
	>
		{#snippet item(g: TwinGroup)}<TwinCard group={g} />{/snippet}
	</GroupList>
{:else}
	<GroupList
		load={api.inclusions}
		noun="included folders"
		defaultMin={1 << 20}
		note="A scattered folder can contain sub-folders that are fully contained elsewhere: both are listed."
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
