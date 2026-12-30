<script lang="ts">
	import EmptyFolders from '#lib/components/EmptyFolders.svelte';
	import Triage from '#lib/components/Triage.svelte';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
</script>

{#if data.which === 'empty'}<EmptyFolders />{:else}<Triage which={data.which} />{/if}
