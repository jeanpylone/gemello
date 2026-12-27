<script lang="ts">
	import { t } from '#lib/i18n.svelte.ts';
	import { canReveal, reveal } from '#lib/reveal.ts';

	let { path }: { path: string } = $props();
	let local = $state(true);
	canReveal().then((v) => (local = v));
</script>

<button
	type="button"
	class="reveal"
	title={local ? t('reveal.show') : t('reveal.copy')}
	aria-label={local ? t('reveal.show') : t('reveal.copy')}
	onclick={(e) => {
		e.stopPropagation();
		reveal(path);
	}}
>
	{#if local}
		<svg viewBox="0 0 16 16" aria-hidden="true"
			><path
				d="M1.5 3.5h4l1.5 1.5h7.5v7.5a1 1 0 0 1-1 1h-11a1 1 0 0 1-1-1z M1.5 6.5h13"
				fill="none"
				stroke="currentColor"
				stroke-width="1.3"
				stroke-linejoin="round"
			/></svg
		>
	{:else}
		<svg viewBox="0 0 16 16" aria-hidden="true"
			><path
				d="M5.5 5.5h7v8h-7z M3.5 10.5v-8h7"
				fill="none"
				stroke="currentColor"
				stroke-width="1.3"
				stroke-linejoin="round"
			/></svg
		>
	{/if}
</button>

<style>
	.reveal {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		flex: 0 0 auto;
		width: 22px;
		height: 22px;
		padding: 0;
		margin-inline-start: 4px;
		border: 1px solid transparent;
		border-radius: 5px;
		background: none;
		color: var(--muted);
		cursor: pointer;
	}
	.reveal:hover,
	.reveal:focus-visible {
		color: var(--accent);
		border-color: var(--border);
		background: var(--surface, transparent);
	}
	svg {
		width: 15px;
		height: 15px;
	}
</style>
