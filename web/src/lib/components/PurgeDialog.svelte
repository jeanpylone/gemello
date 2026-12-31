<script lang="ts">
	import { bytes } from '#lib/format.ts';
	import { t } from '#lib/i18n.svelte.ts';
	import PathLabel from './PathLabel.svelte';

	type File = { name: string; size: number; copies: { path: string; volume?: string }[] };
	/**
	 * Asks twice before every copy of one or several files goes: the copies
	 * and the space freed, then a box to tick before the button works.
	 */
	let {
		files,
		folders = false,
		onconfirm,
		onclose
	}: {
		files: File[];
		/** Whole folders go, not every copy of a file. */
		folders?: boolean;
		onconfirm: () => void;
		onclose: () => void;
	} = $props();

	let dialog = $state<HTMLDialogElement | null>(null);
	let sure = $state(false);
	$effect(() => {
		dialog?.showModal();
	});
	const n = $derived(files.reduce((a, f) => a + f.copies.length, 0));
	const size = $derived(files.reduce((a, f) => a + f.size * f.copies.length, 0));
	const one = $derived(files.length === 1);
</script>

<dialog bind:this={dialog} onclose={() => onclose()} aria-labelledby="purge-title">
	<h2 id="purge-title">
		{one
			? t(folders ? 'purge.dirs_title' : 'purge.title', { name: files[0].name })
			: t(folders ? 'purge.dirs_title_n' : 'purge.title_n', { n: files.length })}
	</h2>
	<p>{t(folders ? 'purge.dirs_intro' : 'purge.intro', { n, size: bytes(size) })}</p>
	<ul>
		{#if one}
			{#each files[0].copies as c, i (i)}
				<li>
					<div class="copy">
						<PathLabel path={c.path} online reveal={false} />{#if c.volume}<small
								>· {c.volume}</small
							>{/if}
					</div>
				</li>
			{/each}
		{:else}
			{#each files as f, i (i)}
				<li>
					<b>{f.name}</b>
					<small
						>· {folders ? f.copies[0].path : t('big.copies', { n: f.copies.length })} · {bytes(
							f.size * f.copies.length
						)}</small
					>
				</li>
			{/each}
		{/if}
	</ul>
	<p class="muted">{t(folders ? 'purge.dirs_safety' : 'purge.safety')}</p>
	<label class="sure">
		<input type="checkbox" bind:checked={sure} />
		<b>{folders ? t('purge.dirs_sure') : one ? t('purge.sure') : t('purge.sure_n')}</b>
	</label>
	<div class="actions">
		<button class="danger" disabled={!sure} onclick={() => (onconfirm(), dialog?.close())}
			>{t(folders ? 'purge.dirs_confirm' : 'purge.confirm', { n })}</button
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
	.copy {
		display: flex;
		gap: 6px;
		align-items: baseline;
	}
	.copy small {
		flex: none;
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
