<script lang="ts">
	import { bytes } from '#lib/format.ts';
	import { t } from '#lib/i18n.svelte.ts';
	import PathLabel from './PathLabel.svelte';

	/**
	 * Asks twice before every copy of a file goes: the list of copies and the
	 * space freed, then a box to tick before the button works.
	 */
	let {
		name,
		size,
		copies,
		onconfirm,
		onclose
	}: {
		name: string;
		size: number;
		copies: { path: string; volume?: string }[];
		onconfirm: () => void;
		onclose: () => void;
	} = $props();

	let dialog = $state<HTMLDialogElement | null>(null);
	let sure = $state(false);
	$effect(() => {
		dialog?.showModal();
	});
</script>

<dialog bind:this={dialog} onclose={() => onclose()} aria-labelledby="purge-title">
	<h2 id="purge-title">{t('purge.title', { name })}</h2>
	<p>{t('purge.intro', { n: copies.length, size: bytes(size * copies.length) })}</p>
	<ul>
		{#each copies as c, i (i)}
			<li>
				<PathLabel path={c.path} online />{#if c.volume}<small> · {c.volume}</small>{/if}
			</li>
		{/each}
	</ul>
	<p class="muted">{t('purge.safety')}</p>
	<label class="sure">
		<input type="checkbox" bind:checked={sure} />
		<b>{t('purge.sure')}</b>
	</label>
	<div class="actions">
		<button class="danger" disabled={!sure} onclick={() => (onconfirm(), dialog?.close())}
			>{t('purge.confirm', { n: copies.length })}</button
		>
		<button onclick={() => dialog?.close()}>{t('purge.cancel')}</button>
	</div>
</dialog>

<style>
	dialog {
		max-width: 720px;
		width: calc(100% - 40px);
		border: 1px solid var(--border);
		border-radius: 10px;
		padding: 20px 22px;
		background: var(--surface);
		color: var(--text);
	}
	dialog::backdrop {
		background: rgba(10, 12, 16, 0.45);
	}
	h2 {
		margin: 0 0 8px;
		font-size: 18px;
		color: #c92a2a;
	}
	ul {
		margin: 8px 0;
		padding-inline-start: 18px;
		max-height: 40vh;
		overflow: auto;
		font-size: 13px;
	}
	.sure {
		display: flex;
		gap: 8px;
		align-items: center;
		margin: 12px 0;
		padding: 10px 12px;
		border: 1px solid #e03131;
		border-radius: 8px;
		background: color-mix(in srgb, #e03131 8%, transparent);
	}
	.actions {
		display: flex;
		gap: 8px;
	}
	.danger {
		background: #e03131;
		border-color: #e03131;
		color: white;
	}
	.danger:disabled {
		opacity: 0.45;
	}
</style>
