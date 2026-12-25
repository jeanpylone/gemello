<script lang="ts">
	import { onMount } from 'svelte';
	import { api, type Elsewhere } from '#lib/api.ts';
	import { bytes, count, percent } from '#lib/format.ts';
	import { t, th } from '#lib/i18n.svelte.ts';
	import PathLabel from './PathLabel.svelte';

	/** Where the copies of folder `id`'s files are, each place one click from the comparison. */
	let { id, name, onclose }: { id: number; name: string; onclose: () => void } = $props();

	let dialog = $state<HTMLDialogElement | null>(null);
	let view = $state<Elsewhere | null>(null);
	let error = $state<string | null>(null);

	onMount(() => {
		dialog?.showModal();
		api
			.elsewhere(id)
			.then((v) => (view = v))
			.catch((e: Error) => (error = e.message));
	});
</script>

<dialog bind:this={dialog} {onclose} onclick={(e) => e.target === dialog && dialog?.close()}>
	<header>
		<h2>{t('elsewhere.title', { name })}</h2>
		<button class="x" onclick={() => dialog?.close()} aria-label={t('compare.close')}>✕</button>
	</header>
	{#if error}
		<p class="error">{error}</p>
	{:else if !view}
		<p class="muted">{t('common.loading')}</p>
	{:else}
		<div class="self"><PathLabel path={view.dir.path} /></div>
		<p>
			{@html th('elsewhere.summary', { n: count(view.dup_files), size: bytes(view.dup_bytes) })}
			{#if view.inside_bytes > 0}{t('elsewhere.inside', { size: bytes(view.inside_bytes) })}{/if}
		</p>
		{#if view.places.length === 0}
			<p class="muted">{t('elsewhere.none')}</p>
		{:else}
			<ul>
				{#each view.places as p (p.entry_id)}
					<li>
						<div class="where">
							<PathLabel path={p.path} online={p.online || p.remote} />
							<span class="muted num small"
								>{t('elsewhere.found', { n: p.files, size: bytes(p.bytes) })}</span
							>
						</div>
						<span
							class="share"
							title={t('elsewhere.share', { pct: percent(p.bytes, view.dir.bytes) })}
						>
							<i style:width="{Math.min(1, p.bytes / Math.max(view.dir.bytes, 1)) * 100}%"></i>
							<em>{percent(p.bytes, view.dir.bytes)}</em>
						</span>
						<a class="button" href="/compare?a={id}&b={p.entry_id}" onclick={() => dialog?.close()}
							>{t('elsewhere.compare')}</a
						>
					</li>
				{/each}
			</ul>
			{#if view.more > 0}<p class="muted small">{t('elsewhere.more', { n: view.more })}</p>{/if}
			<p class="muted small">{t('elsewhere.hint')}</p>
		{/if}
	{/if}
</dialog>

<style>
	dialog {
		width: min(860px, 94vw);
		max-height: 84vh;
		border: 1px solid var(--border);
		border-radius: 12px;
		padding: 18px 20px;
		background: var(--surface);
		color: inherit;
		box-shadow: 0 12px 40px rgba(0, 0, 0, 0.2);
	}
	dialog::backdrop {
		background: rgba(0, 0, 0, 0.35);
	}
	header {
		display: flex;
		align-items: center;
		gap: 10px;
	}
	h2 {
		flex: 1;
		margin: 0;
		font-size: 17px;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.self {
		font-size: 12.5px;
		margin-top: 4px;
	}
	.x {
		border: 0;
		background: none;
		font-size: 16px;
		color: var(--muted);
	}
	ul {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 4px;
	}
	li {
		display: grid;
		grid-template-columns: minmax(0, 1fr) 110px auto;
		gap: 12px;
		align-items: center;
		padding: 6px 8px;
		border-radius: 6px;
	}
	li:hover {
		background: var(--surface-2);
	}
	.where {
		display: grid;
		gap: 2px;
		min-width: 0;
		font-size: 13px;
	}
	.small {
		font-size: 12px;
	}
	.share {
		position: relative;
		height: 18px;
		border-radius: 4px;
		overflow: hidden;
		background: var(--surface-2);
	}
	.share i {
		position: absolute;
		inset: 0 auto 0 0;
		background: color-mix(in srgb, var(--dup) 45%, transparent);
	}
	.share em {
		position: relative;
		font-style: normal;
		font-size: 11.5px;
		font-weight: 600;
		padding-inline-start: 6px;
		line-height: 18px;
	}
	.button {
		text-decoration: none;
		border: 1px solid var(--border);
		border-radius: 6px;
		padding: 4px 10px;
		font-size: 13px;
		color: inherit;
	}
	.button:hover {
		background: var(--surface-2);
	}
</style>
