<script lang="ts">
	import type { Snippet } from 'svelte';
	import { api, type DirChildren, type DirOrder } from '#lib/api.ts';
	import { bytes, count, percent } from '#lib/format.ts';
	import { t } from '#lib/i18n.svelte.ts';
	import IndexTree from './IndexTree.svelte';

	/**
	 * One row of the global tree (a machine, a disk, a folder…) and, once
	 * opened, its children: given by `children`, or loaded from the index for
	 * folder `node`.
	 */
	let {
		name,
		bytes: size,
		files,
		dup,
		parentBytes,
		depth = 0,
		order,
		node = null,
		expandable = node !== null,
		initiallyOpen = false,
		kind = 'dir',
		twin = null,
		offline = false,
		title = undefined,
		children = undefined
	}: {
		name: string;
		bytes: number;
		files: number;
		dup: number;
		/** Size of the parent, for the share bar (none at the top). */
		parentBytes: number | null;
		depth?: number;
		order: DirOrder;
		/** Folder whose sub-folders are loaded when opened. */
		node?: number | null;
		expandable?: boolean;
		initiallyOpen?: boolean;
		kind?: 'machine' | 'volume' | 'dir' | 'files' | 'more';
		twin?: number | null;
		offline?: boolean;
		title?: string;
		children?: Snippet<[number]>;
	} = $props();

	// svelte-ignore state_referenced_locally
	let open = $state(initiallyOpen);
	let level = $state<DirChildren | null>(null);
	let failed = $state<string | null>(null);

	$effect(() => {
		if (!open || node === null || children) return;
		const o = order;
		api
			.dirs(node, o)
			.then((v) => {
				level = v;
				failed = v ? null : t('tree.not_analysed');
			})
			.catch((e: Error) => (failed = e.message));
	});

	const share = $derived(parentBytes ? Math.min(1, size / parentBytes) : 1);
	const dupShare = $derived(size ? Math.min(1, dup / size) : 0);
	const full = $derived(size > 0 && dup >= size);
	const pad = $derived(`${depth * 18}px`);
</script>

<li>
	<div class={['row', kind, { offline }]}>
		<div class="name" style:padding-inline-start={pad}>
			{#if expandable}
				<button
					type="button"
					class="twisty"
					aria-expanded={open}
					aria-label={open ? t('tree.close') : t('tree.open')}
					onclick={() => (open = !open)}>{open ? '▾' : '▸'}</button
				>
			{:else}
				<span class="twisty" aria-hidden="true"></span>
			{/if}
			<span class={['label', { mono: kind === 'dir' }]} {title}>{name}</span>
			{#if offline}<span class="badge">{t('card.offline')}</span>{/if}
			{#if twin !== null && node !== null}
				<a class="badge twin" href="/compare?a={node}&b={twin}" title={t('tree.twin_title')}
					>{t('tree.twin')}</a
				>
			{:else if full && kind === 'dir'}
				<span class="badge dupb" title={t('tree.all_dup_title')}>{t('tree.all_dup')}</span>
			{/if}
			{#if node !== null && (kind === 'dir' || kind === 'volume')}
				<a class="map" href="/map?node={node}" title={t('tree.map')} aria-label={t('tree.map')}>▦</a
				>
			{/if}
		</div>
		<div class="num size">{bytes(size)}</div>
		<div class="num files">{count(files)}</div>
		<div class="dupcol">
			<span
				class="bar"
				title={t('tree.bar_title', { share: percent(size, parentBytes ?? size) })}
				aria-hidden="true"
			>
				<span class="fill" style:width="{share * 100}%">
					<span class="dupfill" style:width="{dupShare * 100}%"></span>
				</span>
			</span>
			<span class={['num', 'duptext', { zero: dup === 0 }]}
				>{dup ? `${bytes(dup)} · ${percent(dup, size)}` : '—'}</span
			>
		</div>
	</div>
	{#if open}
		{#if children}
			<ul>{@render children(depth + 1)}</ul>
		{:else if failed}
			<p class="hint" style:padding-inline-start="{(depth + 1) * 18 + 26}px">{failed}</p>
		{:else if level === null}
			<p class="hint" style:padding-inline-start="{(depth + 1) * 18 + 26}px">
				{t('common.loading')}
			</p>
		{:else}
			<ul>
				{#each level.dirs as d (d.entry_id)}
					<IndexTree
						name={d.name}
						bytes={d.bytes}
						files={d.files}
						dup={d.dup_bytes}
						parentBytes={size}
						depth={depth + 1}
						{order}
						node={d.entry_id}
						expandable={d.has_subdirs}
						twin={d.twin}
						{offline}
					/>
				{/each}
				{#if level.more > 0}
					<IndexTree
						kind="more"
						name={t('tree.more', { n: level.more })}
						bytes={level.more_bytes}
						files={0}
						dup={0}
						parentBytes={size}
						depth={depth + 1}
						{order}
					/>
				{/if}
				{#if level.own_files > 0}
					<IndexTree
						kind="files"
						name={t('tree.own_files', { n: level.own_files })}
						bytes={level.own_bytes}
						files={level.own_files}
						dup={level.own_dup_bytes}
						parentBytes={size}
						depth={depth + 1}
						{order}
					/>
				{/if}
				{#if level.dirs.length === 0 && level.own_files === 0}
					<p class="hint" style:padding-inline-start="{(depth + 1) * 18 + 26}px">
						{t('tree.empty')}
					</p>
				{/if}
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
		display: grid;
		grid-template-columns: minmax(0, 1fr) 90px 90px minmax(150px, 230px);
		align-items: center;
		gap: 12px;
		min-height: 30px;
		padding: 0 12px;
		border-radius: 6px;
	}
	.row:hover {
		background: var(--surface-2);
	}
	.row.machine {
		font-weight: 600;
	}
	.row.volume .label {
		font-weight: 600;
	}
	.row.files .label,
	.row.more .label {
		color: var(--muted);
		font-style: italic;
	}
	.row.offline .label {
		color: var(--muted);
	}
	.name {
		display: flex;
		align-items: center;
		gap: 6px;
		min-width: 0;
	}
	.twisty {
		flex: none;
		border: none;
		background: none;
		padding: 0 4px;
		width: 22px;
		color: var(--muted);
	}
	.label {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		min-width: 0;
	}
	.label.mono {
		font-family: var(--mono);
		font-size: 13px;
	}
	.badge {
		flex: none;
	}
	.badge.twin {
		background: var(--accent-soft);
		color: var(--accent);
		text-decoration: none;
	}
	.badge.dupb {
		background: var(--dup-soft);
		color: var(--dup);
	}
	.map {
		flex: none;
		color: var(--muted);
		text-decoration: none;
		opacity: 0;
		padding: 0 4px;
	}
	.row:hover .map,
	.map:focus-visible {
		opacity: 1;
	}
	.size,
	.files {
		text-align: end;
		white-space: nowrap;
	}
	.files {
		color: var(--muted);
	}
	.dupcol {
		display: flex;
		align-items: center;
		gap: 8px;
		min-width: 0;
	}
	.bar {
		flex: none;
		width: 70px;
		height: 8px;
		border-radius: 4px;
		background: var(--surface-2);
		overflow: hidden;
	}
	.fill {
		display: block;
		height: 100%;
		background: var(--tile);
	}
	.dupfill {
		display: block;
		height: 100%;
		background: var(--dup);
	}
	.duptext {
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
		font-size: 12.5px;
		color: var(--dup);
	}
	.duptext.zero {
		color: var(--muted);
	}
	.hint {
		color: var(--muted);
		font-size: 12.5px;
		margin: 2px 0;
	}
	@media (max-width: 700px) {
		.row {
			grid-template-columns: minmax(0, 1fr) 80px minmax(90px, 120px);
		}
		.files {
			display: none;
		}
		.bar {
			display: none;
		}
	}
</style>
