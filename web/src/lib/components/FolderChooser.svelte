<script lang="ts">
	import { untrack } from 'svelte';
	import { api, type Listing, type Volume } from '#lib/api.ts';
	import { t } from '#lib/i18n.svelte.ts';

	/** Picks a folder on any disk of any machine (move, copy, rules). */
	let {
		title,
		action,
		start = null,
		onpick,
		onclose
	}: {
		title: string;
		/** The button's text. */
		action: string;
		/** A folder to open first. */
		start?: number | null;
		onpick: (id: number, path: string) => void;
		onclose: () => void;
	} = $props();

	let dialog = $state<HTMLDialogElement | null>(null);
	$effect(() => {
		dialog?.showModal();
	});
	let volumes = $state<Volume[]>([]);
	api.summary().then((s) => (volumes = s.volumes.filter((v) => v.root_entry !== null)));
	let node = $state<number | null>(untrack(() => start));
	let listing = $state<Listing | null>(null);
	let failed = $state<string | null>(null);
	$effect(() => {
		const want = node;
		if (want === null) {
			listing = null;
			return;
		}
		api
			.ls({ node: want, limit: 1000 })
			.then((l) => {
				if (want === node) listing = l;
			})
			.catch((e: Error) => (failed = e.message));
	});
	const dirs = $derived(listing?.items.filter((i) => i.dir) ?? []);
	const vlabel = (v: Volume) => v.label ?? v.mount_hint ?? v.fs_uuid;
	const reachable = $derived(!listing || listing.online || listing.remote);
</script>

<dialog bind:this={dialog} onclose={() => onclose()} aria-labelledby="pick-title">
	<h2 id="pick-title">{title}</h2>
	<nav class="crumbs" aria-label={t('files.where_am_i')}>
		<button class="link" onclick={() => (node = null)}>{t('pick.disks')}</button>
		{#if listing}
			{#each listing.crumbs as c, i (c.entry_id)}
				<span aria-hidden="true">›</span>
				<button class="link" onclick={() => (node = c.entry_id)}
					>{i === 0 ? listing.volume : c.name}</button
				>
			{/each}
			<span aria-hidden="true">›</span>
			<b
				>{listing.crumbs.length
					? listing.path.split(/[/\\]/).filter(Boolean).at(-1)
					: listing.volume}</b
			>
		{/if}
	</nav>
	<ul class="list">
		{#if node === null}
			{#each volumes as v (v.id)}
				<li>
					<button onclick={() => (node = v.root_entry)}>
						<span class={['dot', { off: !v.online }]} aria-hidden="true"></span>
						{vlabel(v)}
						<small class="muted">{v.remote ? v.node : ''}</small>
					</button>
				</li>
			{/each}
		{:else}
			{#each dirs as d (d.entry_id)}
				<li>
					<button onclick={() => (node = d.entry_id)}>
						<span class="folder" aria-hidden="true">📁</span>
						{d.name}
					</button>
				</li>
			{:else}
				<li class="muted empty">{listing ? t('pick.no_sub') : t('common.loading')}</li>
			{/each}
		{/if}
	</ul>
	{#if failed}<p class="error">{failed}</p>{/if}
	{#if listing && !reachable}<p class="muted">{t('pick.offline')}</p>{/if}
	<div class="actions">
		<button
			class="primary"
			disabled={!listing || !reachable}
			onclick={() => {
				if (listing) onpick(listing.entry_id, listing.path);
				dialog?.close();
			}}>{action}</button
		>
		<button onclick={() => dialog?.close()}>{t('common.cancel')}</button>
		{#if listing}<small class="muted path" title={listing.path}>{listing.path}</small>{/if}
	</div>
</dialog>

<style>
	dialog {
		max-width: 620px;
		width: calc(100% - 40px);
		border: 1px solid var(--border);
		border-radius: 10px;
		padding: 18px 20px;
		background: var(--surface);
		color: var(--text);
	}
	dialog::backdrop {
		background: rgba(10, 12, 16, 0.45);
	}
	h2 {
		margin: 0 0 10px;
		font-size: 17px;
	}
	.crumbs {
		display: flex;
		flex-wrap: wrap;
		gap: 4px 6px;
		align-items: center;
		font-size: 13px;
		margin-bottom: 8px;
	}
	.link {
		border: none;
		background: none;
		padding: 0;
		color: var(--accent);
		cursor: pointer;
		font: inherit;
	}
	.list {
		list-style: none;
		margin: 0;
		padding: 4px;
		height: 45vh;
		overflow: auto;
		border: 1px solid var(--border);
		border-radius: 8px;
	}
	.list button {
		display: flex;
		align-items: center;
		gap: 8px;
		width: 100%;
		padding: 6px 8px;
		border: none;
		border-radius: 6px;
		background: none;
		text-align: start;
		font-size: 13px;
		cursor: pointer;
	}
	.list button:hover,
	.list button:focus-visible {
		background: var(--accent-soft);
	}
	.empty {
		padding: 10px;
		font-size: 13px;
	}
	.dot {
		width: 8px;
		height: 8px;
		border-radius: 50%;
		background: var(--accent);
	}
	.dot.off {
		background: var(--muted);
	}
	.actions {
		display: flex;
		gap: 8px;
		align-items: center;
		margin-top: 12px;
		min-width: 0;
	}
	.primary {
		background: var(--accent);
		border-color: var(--accent);
		color: #fff;
	}
	.path {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		direction: rtl;
		text-align: start;
	}
	.error {
		color: var(--bad);
	}
</style>
