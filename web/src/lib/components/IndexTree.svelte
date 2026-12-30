<script lang="ts">
	import { getContext, type Snippet } from 'svelte';
	import { api, type DirChildren, type DirOrder, type RoleName, type TagOn } from '#lib/api.ts';
	import { cart, toast } from '#lib/cart.svelte.ts';
	import { bytes, count, percent } from '#lib/format.ts';
	import { t, type Key } from '#lib/i18n.svelte.ts';
	import IndexTree from './IndexTree.svelte';
	import Elsewhere from './Elsewhere.svelte';
	import TagChips from './TagChips.svelte';
	import TagPicker from './TagPicker.svelte';
	import Reveal from './Reveal.svelte';
	import { canReveal, reveal } from '#lib/reveal.ts';

	/** Folder roles, by folder (set by the Explore page). */
	const roles = getContext<{ get: (id: number) => RoleName | undefined } | undefined>('roles');
	/** Folders' own tags (set by the Explore page). */
	const folderTags = getContext<
		{ get: (id: number) => TagOn[] | undefined; set: (id: number, on: TagOn[]) => void } | undefined
	>('folderTags');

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
		path = null,
		volume = null,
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
		/** Where the folder is (actions). */
		path?: string | null;
		/** The disk, for a disk row (its settings). */
		volume?: number | null;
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
	const role = $derived(kind === 'dir' && node !== null ? roles?.get(node) : undefined);
	const childPath = (name: string) =>
		level ? `${level.path.replace(/[/\\]$/, '')}/${name}` : null;

	let menu = $state(false);
	/** The file manager opens on this machine (else the path is copied). */
	let local = $state(true);
	canReveal().then((v) => (local = v));
	/** The tag menu, opened from the actions. */
	let tagging = $state(false);
	const myTags = $derived(kind === 'dir' && node !== null ? (folderTags?.get(node) ?? []) : []);
	/** Where the duplicates of this folder are (dialog). */
	let where = $state(false);
	const q = (o: Record<string, string | number>) =>
		new URLSearchParams(Object.entries(o).map(([k, v]) => [k, String(v)])).toString();
	async function clean() {
		menu = false;
		if (node === null) return;
		try {
			const r = await api.cartClean(node);
			cart.refresh();
			if (r.added) toast(t('rec.added', { n: r.added, size: bytes(r.bytes) }));
			else toast(t('explore.clean_none'), true);
		} catch (e) {
			toast((e as Error).message, true);
		}
	}
	async function exclude() {
		menu = false;
		if (!path || !confirm(t('explore.exclude_confirm', { path }))) return;
		try {
			await api.exclude(path);
			toast(t('explore.excluded', { path }));
		} catch (e) {
			toast((e as Error).message, true);
		}
	}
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
			{#if parentBytes && (kind === 'dir' || kind === 'volume' || kind === 'files')}
				<span class="pc" title={t('explore.pct_title', { share: percent(size, parentBytes) })}
					><i style:width="{share * 100}%"></i><em>{percent(size, parentBytes)}</em></span
				>
			{/if}
			{#if node !== null}
				<a class={['label', 'open', { mono: kind === 'dir' }]} {title} href="/files?node={node}"
					>{name}</a
				>
			{:else}
				<span class="label" {title}>{name}</span>
			{/if}
			{#if role}<a class="badge role" href="/rules">{t(`role.${role}` as Key)}</a>{/if}
			{#if tagging && node !== null}
				<TagPicker
					entries={[node]}
					startOpen
					onclose={() => (tagging = false)}
					onchange={(on) => folderTags?.set(node!, on)}
				/>
			{:else if myTags.length}<TagChips on={myTags} inherited={false} />{/if}
			{#if offline}<span class="badge">{t('card.offline')}</span>{/if}
			{#if twin !== null && node !== null}
				<a class="badge twin" href="/compare?a={node}&b={twin}" title={t('tree.twin_title')}
					>{t('tree.twin')}</a
				>
			{:else if full && kind === 'dir'}
				<span class="badge dupb" title={t('tree.all_dup_title')}>{t('tree.all_dup')}</span>
			{/if}
			{#if (kind === 'dir' && node !== null) || (kind === 'volume' && volume !== null)}
				<span
					class="actions"
					onfocusout={(e) => {
						if (!e.currentTarget.contains(e.relatedTarget as Node | null)) menu = false;
					}}
				>
					<button
						type="button"
						class="more"
						aria-haspopup="menu"
						aria-expanded={menu}
						title={t('explore.actions')}
						onclick={() => (menu = !menu)}>⋯</button
					>
					{#if path}<span class="show"><Reveal {path} /></span>{/if}
					{#if menu}
						<span
							class="menu"
							role="menu"
							tabindex="-1"
							onkeydown={(e) => e.key === 'Escape' && (menu = false)}
						>
							{#if kind === 'volume'}
								<a role="menuitem" href="/folders?{q({ scope: 'volume', id: volume! })}#local"
									>{t('explore.settings_disk')}</a
								>
							{:else}
								{#if dup > 0 && !(role && ['sync', 'backup', 'archive', 'reference'].includes(role))}
									<button role="menuitem" onclick={clean} title={t('explore.clean_hint')}
										>{t('explore.clean')}</button
									>
								{/if}
								{#if dup > 0}
									<button role="menuitem" onclick={() => ((menu = false), (where = true))}
										>{t('explore.where')}</button
									>
								{/if}
								{#if twin !== null}
									<a role="menuitem" href="/compare?a={node}&b={twin}">{t('explore.compare')}</a>
								{/if}
								<a role="menuitem" href="/rules?{q({ entry: node!, path: path ?? name })}"
									>{t('explore.role')}</a
								>
								<button role="menuitem" onclick={() => ((menu = false), (tagging = true))}
									>{t('explore.tags')}</button
								>
								<a
									role="menuitem"
									href="/folders?{q({ scope: 'dir', id: node!, path: path ?? name })}#local"
									>{t('explore.settings_dir')}</a
								>
								{#if path}
									<button role="menuitem" onclick={() => ((menu = false), reveal(path!))}
										>{local ? t('reveal.show') : t('reveal.copy')}</button
									>
									<button role="menuitem" onclick={exclude}>{t('explore.exclude')}</button>
								{/if}
							{/if}
						</span>
					{/if}
				</span>
			{/if}
		</div>
		<div class="num size">{bytes(size)}</div>
		<div class="num files">{count(files)}</div>
		<div class="dupcol">
			<span class="bar" title={t('tree.legend_dup')} aria-hidden="true">
				<span class="dupfill" style:width="{dupShare * 100}%"></span>
			</span>
			{#if dup > 0 && kind === 'dir' && node !== null}
				<button class="num duptext link" title={t('explore.where')} onclick={() => (where = true)}
					>{bytes(dup)} · {percent(dup, size)}</button
				>
			{:else}
				<span class={['num', 'duptext', { zero: dup === 0 }]}
					>{dup ? `${bytes(dup)} · ${percent(dup, size)}` : '—'}</span
				>
			{/if}
			{#if where && node !== null}
				<Elsewhere id={node} {name} onclose={() => (where = false)} />
			{/if}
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
						path={childPath(d.name)}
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
	.open {
		color: inherit;
	}
	.open:hover {
		color: var(--accent);
	}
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
	.pc {
		flex: none;
		position: relative;
		width: 52px;
		height: 18px;
		border-radius: 4px;
		overflow: hidden;
		background: var(--surface-2);
	}
	.pc i {
		position: absolute;
		inset: 0 auto 0 0;
		background: color-mix(in srgb, var(--ok, #178a4c) 35%, transparent);
	}
	.pc em {
		position: relative;
		font-style: normal;
		font-size: 11.5px;
		font-weight: 600;
		padding-inline-start: 5px;
		line-height: 18px;
	}
	.badge.role {
		background: var(--accent-soft);
		color: var(--accent);
		text-decoration: none;
	}
	.actions {
		position: relative;
		flex: none;
		margin-inline-start: auto;
	}
	.more {
		border: none;
		background: none;
		color: var(--muted);
		padding: 0 6px;
		opacity: 0;
		font-size: 16px;
		line-height: 1;
	}
	.show {
		display: inline-flex;
		opacity: 0;
	}
	.row:hover .show,
	.show:focus-within {
		opacity: 1;
	}
	.row:hover .more,
	.more:focus-visible,
	.more[aria-expanded='true'] {
		opacity: 1;
	}
	.menu {
		position: absolute;
		inset-inline-end: 0;
		top: 100%;
		z-index: 20;
		display: flex;
		flex-direction: column;
		min-width: 250px;
		padding: 4px;
		background: var(--surface);
		border: 1px solid var(--border);
		border-radius: 8px;
		box-shadow: 0 6px 20px rgba(0, 0, 0, 0.12);
	}
	.menu a,
	.menu button {
		text-align: start;
		border: none;
		background: none;
		padding: 7px 10px;
		border-radius: 6px;
		color: inherit;
		text-decoration: none;
		font: inherit;
		font-size: 13px;
		font-weight: 400;
		cursor: pointer;
	}
	.menu a:hover,
	.menu button:hover {
		background: var(--surface-2);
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
	button.duptext {
		border: 0;
		background: none;
		padding: 0;
		font: inherit;
		font-size: 12.5px;
		cursor: pointer;
		text-align: start;
	}
	button.duptext:hover {
		text-decoration: underline;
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
