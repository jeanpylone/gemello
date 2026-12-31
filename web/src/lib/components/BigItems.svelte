<script lang="ts">
	import { replaceState } from '$app/navigation';
	import { page } from '$app/state';
	import { t } from '#lib/i18n.svelte.ts';
	import BigList from './BigList.svelte';

	/** What takes the most room: big files, or folders of many small ones. */
	let folders = $state(page.url.searchParams.get('show') === 'folders');
	function show(f: boolean) {
		folders = f;
		replaceState(f ? '?show=folders' : page.url.pathname, {});
	}
</script>

<div class="seg" role="group" aria-label={t('triage.big')}>
	<button aria-pressed={!folders} onclick={() => show(false)}>{t('triage.files')}</button>
	<button aria-pressed={folders} onclick={() => show(true)}>{t('triage.folders')}</button>
</div>
{#key folders}<BigList mode={folders ? 'folders' : 'files'} />{/key}

<style>
	.seg {
		display: inline-flex;
		border: 1px solid var(--border);
		border-radius: 8px;
		overflow: hidden;
	}
	.seg button {
		border: 0;
		border-radius: 0;
		background: var(--surface);
		color: var(--muted);
	}
	.seg button[aria-pressed='true'] {
		background: var(--accent-soft);
		color: var(--accent);
		font-weight: 600;
	}
</style>
