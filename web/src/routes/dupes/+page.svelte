<script lang="ts">
	import { api, type DupGroup } from '#lib/api.ts';
	import GroupList from '#lib/components/GroupList.svelte';
	import DupCard from '#lib/components/DupCard.svelte';
	import { t } from '#lib/i18n.svelte.ts';
</script>

<svelte:head><title>{t('dupes.title')} · Gemello</title></svelte:head>

<h1>{t('dupes.title')}</h1>
<p class="sub">{t('dupes.intro')}</p>

<GroupList load={api.dupes} countKey="groups.count_files" defaultMin={1 << 20}>
	{#snippet item(g: DupGroup)}<DupCard group={g} />{/snippet}
</GroupList>
