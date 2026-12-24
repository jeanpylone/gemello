<script lang="ts">
	import { api, type BrowseDir } from '#lib/api.ts';
	import { t } from '#lib/i18n.svelte.ts';
	import FolderTree from './FolderTree.svelte';

	/**
	 * One folder of a disk, with a checkbox to keep it up to date (or, inside
	 * a followed folder, to leave it out) and its sub-folders loaded when
	 * opened.
	 */
	let {
		dir,
		version,
		toggle,
		depth = 0
	}: {
		dir: BrowseDir;
		/** Bumped after every change: open nodes reload their children. */
		version: number;
		toggle: (dir: BrowseDir, on: boolean) => Promise<void>;
		depth?: number;
	} = $props();

	let open = $state(false);
	let children = $state<BrowseDir[] | null>(null);
	let failed = $state(false);

	$effect(() => {
		void version;
		if (!open) return;
		api
			.browse(dir.path)
			.then((v) => {
				children = v.dirs;
				failed = false;
			})
			.catch(() => (failed = true));
	});

	const checked = $derived(dir.coverage === 'folder' || dir.coverage === 'inside');
	/** Inside an excluded folder: follows its fate. */
	const locked = $derived(dir.coverage === 'excluded' && !dir.exclusion);
	let box = $state<HTMLInputElement>();
	$effect(() => {
		if (box) box.indeterminate = dir.coverage === 'contains' || dir.partial;
	});
	let busy = $state(false);

	async function change(e: Event) {
		const on = (e.target as HTMLInputElement).checked;
		busy = true;
		try {
			await toggle(dir, on);
		} finally {
			busy = false;
		}
	}
</script>

<li>
	<div class="row" style:padding-inline-start="{depth * 18}px">
		<button
			type="button"
			class="twisty"
			aria-expanded={open}
			aria-label={open ? t('folders.tree.close') : t('folders.tree.open')}
			onclick={() => (open = !open)}>{open ? '▾' : '▸'}</button
		>
		<label class={{ dim: dir.coverage === 'excluded' }}>
			<input
				type="checkbox"
				bind:this={box}
				{checked}
				disabled={busy || locked}
				onchange={change}
				title={dir.coverage === 'inside' ? t('folders.tree.exclude_title') : undefined}
			/>
			<span class="name">{dir.name}</span>
		</label>
		{#if dir.mount}<span class="badge" title={t('folders.tree.mount_title')}
				>{t('folders.tree.mount')}</span
			>{/if}
		{#if dir.coverage === 'folder'}<span class="badge ok">{t('folders.tree.followed')}</span>{/if}
		{#if dir.exclusion}<span class="badge">{t('folders.tree.excluded')}</span>{/if}
	</div>
	{#if open}
		{#if failed}
			<p class="hint" style:padding-inline-start="{(depth + 1) * 18 + 24}px">
				{t('folders.tree.unreadable')}
			</p>
		{:else if children === null}
			<p class="hint" style:padding-inline-start="{(depth + 1) * 18 + 24}px">
				{t('common.loading')}
			</p>
		{:else if children.length === 0}
			<p class="hint" style:padding-inline-start="{(depth + 1) * 18 + 24}px">
				{t('folders.no_subfolders')}
			</p>
		{:else}
			<ul>
				{#each children as c (c.path)}
					<FolderTree dir={c} {version} {toggle} depth={depth + 1} />
				{/each}
			</ul>
		{/if}
	{/if}
</li>

<style>
	ul {
		list-style: none;
		margin: 0;
		padding: 0;
	}
	.row {
		display: flex;
		align-items: center;
		gap: 6px;
		min-height: 28px;
		border-radius: 6px;
	}
	.row:hover {
		background: var(--surface-2);
	}
	.twisty {
		border: none;
		background: none;
		padding: 0 4px;
		width: 22px;
		color: var(--muted);
	}
	label {
		display: flex;
		align-items: center;
		gap: 6px;
		min-width: 0;
		cursor: pointer;
	}
	label.dim .name {
		color: var(--muted);
	}
	.name {
		overflow-wrap: anywhere;
	}
	.hint {
		color: var(--muted);
		font-size: 12.5px;
		margin: 2px 0;
	}
</style>
