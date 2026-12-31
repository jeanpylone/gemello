<script lang="ts">
	import AlikeFiles from '#lib/components/AlikeFiles.svelte';
	import BigItems from '#lib/components/BigItems.svelte';
	import Deleted from '#lib/components/Deleted.svelte';
	import EmptyFolders from '#lib/components/EmptyFolders.svelte';
	import NearFolders from '#lib/components/NearFolders.svelte';
	import Triage from '#lib/components/Triage.svelte';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
</script>

{#if data.which === 'empty'}<EmptyFolders />
{:else if data.which === 'near'}<NearFolders />
{:else if data.which === 'versions'}<AlikeFiles />
{:else if data.which === 'big'}<BigItems />
{:else if data.which === 'deleted'}<Deleted />
{:else}<Triage which={data.which} />{/if}
