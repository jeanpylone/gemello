<script lang="ts">
	import { api, type TwinGroup } from '#lib/api.ts';
	import GroupList from '#lib/components/GroupList.svelte';
	import TwinCard from '#lib/components/TwinCard.svelte';
</script>

<svelte:head><title>Twin folders · Gemello</title></svelte:head>

<h1>Twin folders</h1>
<p class="sub">
	Folders holding the same files. <em>Identical</em> copies also share names and layout;
	<em>same content</em> means the files were renamed or reorganised (letters mark each layout).
</p>

<GroupList
	load={api.twins}
	noun="folders"
	defaultMin={1 << 20}
	note="Groups can overlap (a folder and its sub-folder may appear in different groups): the total is an upper bound until action plans compute exact savings."
>
	{#snippet item(g: TwinGroup)}<TwinCard group={g} />{/snippet}
</GroupList>
