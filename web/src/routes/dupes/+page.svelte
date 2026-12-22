<script lang="ts">
	import { api, type DupGroup } from '#lib/api.ts';
	import GroupList from '#lib/components/GroupList.svelte';
	import DupCard from '#lib/components/DupCard.svelte';
</script>

<svelte:head><title>Duplicate files · Gemello</title></svelte:head>

<h1>Duplicate files</h1>
<p class="sub">Files with identical content (BLAKE3), wherever they are. Hard links count once.</p>

<GroupList load={api.dupes} noun="files" defaultMin={1 << 20}>
	{#snippet item(g: DupGroup)}<DupCard group={g} />{/snippet}
</GroupList>
