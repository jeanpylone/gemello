<script lang="ts">
	import {
		api,
		FolderError,
		type Activity,
		type BrowseDir,
		type Disk,
		type ExclusionSuggestion,
		type Exclusions,
		type Folder,
		type FoldersView,
		type LocalsView,
		type Scope,
		type Volume
	} from '#lib/api.ts';
	import { ago, bytes, count, percent } from '#lib/format.ts';
	import { t, th } from '#lib/i18n.svelte.ts';
	import PathLabel from '#lib/components/PathLabel.svelte';
	import FolderTree from '#lib/components/FolderTree.svelte';
	import LocalSettings from '#lib/components/LocalSettings.svelte';
	import { files, ignoredIn, minSizeOf, size } from '#lib/ignored.ts';

	let view = $state<FoldersView | null>(null);
	let disks = $state<Disk[] | null>(null);
	let error = $state<string | null>(null);
	let message = $state<string | null>(null);
	let path = $state('');
	let adding = $state(false);
	/** Disks whose folder tree is open, by mount point. */
	let trees = $state<Record<string, BrowseDir[] | null>>({});
	/** Bumped after every change so open trees reload. */
	let version = $state(0);
	let excl = $state<Exclusions | null>(null);
	let suggestions = $state<ExclusionSuggestion[] | null>(null);
	let locals = $state<LocalsView | null>(null);
	/** Disks being forgotten: they leave the list once done. */
	let forgetting = $state<number[]>([]);
	async function forget(v: Volume) {
		if (!confirm(t('sources.forget_confirm', { name: volName(v), n: v.files }))) return;
		try {
			await api.forgetVolume(v.id);
			forgetting = [...forgetting, v.id];
		} catch (e) {
			error = (e as Error).message;
		}
	}
	$effect(() => {
		if (!forgetting.length) return;
		const id = setInterval(async () => {
			await refreshVolumes();
			forgetting = forgetting.filter((f) => volumes?.some((v) => v.id === f));
			if (!forgetting.length) refreshLocals();
		}, 3000);
		return () => clearInterval(id);
	});
	let settingsForm = $state<{ choose: (s: Scope, label: string) => void } | null>(null);
	async function refreshLocals() {
		locals = await api.locals().catch(() => null);
	}
	/** Every indexed disk, local or on a node. */
	let volumes = $state<Volume[] | null>(null);
	async function refreshVolumes() {
		try {
			volumes = (await api.overview()).volumes;
		} catch {
			volumes = [];
		}
	}
	/** Disks grouped by machine, this one first. */
	const machines = $derived.by(() => {
		const m = new Map<string, Volume[]>();
		for (const v of volumes ?? []) m.set(v.node, [...(m.get(v.node) ?? []), v]);
		return [...m.entries()].sort(
			(a, b) => Number(a[1][0].remote) - Number(b[1][0].remote) || a[0].localeCompare(b[0])
		);
	});
	const volName = (v: Volume) =>
		v.label ||
		(v.mount_hint === '/' ? t('folders.disk.system') : v.mount_hint?.split('/').pop()) ||
		v.fs_uuid.slice(0, 8);
	const q = (o: Record<string, string | number>) =>
		new URLSearchParams(Object.entries(o).map(([k, v]) => [k, String(v)])).toString();

	async function refreshExclusions() {
		try {
			excl = await api.exclusions();
		} catch (e) {
			error = (e as Error).message;
		}
	}
	async function refreshSuggestions() {
		try {
			suggestions = await api.exclusionSuggestions();
		} catch {
			suggestions = [];
		}
	}

	async function refresh() {
		try {
			view = await api.folders();
			error = null;
		} catch (e) {
			error = (e as Error).message;
		}
	}

	async function refreshDisks() {
		try {
			disks = await api.disks();
		} catch (e) {
			error = (e as Error).message;
		}
	}

	$effect(() => {
		refresh();
		refreshDisks();
		refreshExclusions();
		refreshSuggestions();
		refreshVolumes();
		refreshLocals();
	});

	// Faster while something happens.
	const busy = $derived(
		(!!view && (!!view.activity || view.folders.some((f) => f.pending || f.mode === 'pending'))) ||
			!!excl?.removing.length
	);
	$effect(() => {
		const timer = setInterval(
			() => {
				refresh();
				if (excl?.removing.length) refreshExclusions();
			},
			busy ? 1500 : 10000
		);
		return () => clearInterval(timer);
	});

	function folderError(e: unknown): string {
		if (e instanceof FolderError) {
			if (e.code === 'not_a_folder') return t('folders.err.not_a_folder');
			if (e.code === 'inside') return t('folders.err.inside', { path: e.path ?? '' });
			if (e.code === 'unreachable') return t('folders.err.unreachable');
			if (e.code === 'not_followed') return t('folders.err.not_followed');
		}
		return (e as Error).message;
	}

	async function changed() {
		version++;
		await Promise.all([refresh(), refreshDisks(), refreshExclusions()]);
	}

	/** Leaves a folder inside a followed one out of the index. */
	async function excludePath(p: string) {
		if (!confirm(t('folders.exclude_confirm', { path: p }))) return false;
		error = null;
		try {
			await api.exclude(p);
			if (suggestions) suggestions = suggestions.filter((s) => !s.path.startsWith(p));
			await changed();
			return true;
		} catch (e) {
			error = folderError(e);
			return false;
		}
	}

	async function includePath(p: string) {
		error = null;
		try {
			await api.include(p);
			message = t('folders.included', { path: p });
			await changed();
			refreshSuggestions();
			return true;
		} catch (e) {
			error = (e as Error).message;
			return false;
		}
	}

	async function addPath(p: string) {
		adding = true;
		message = null;
		error = null;
		try {
			await api.addFolder(p);
			await changed();
			return true;
		} catch (e) {
			error = folderError(e);
			return false;
		} finally {
			adding = false;
		}
	}

	async function add(e: Event) {
		e.preventDefault();
		if (path.trim() && (await addPath(path.trim()))) path = '';
	}

	/** Stops following a folder; asks whether its files leave the index. */
	async function stop(id: number, p: string) {
		if (!confirm(t('folders.remove_confirm', { path: p }))) return false;
		const forget = confirm(t('folders.forget_confirm'));
		try {
			await api.removeFolder(id, forget);
			await changed();
			return true;
		} catch (e) {
			const m = (e as Error).message;
			error = m.includes('being scanned') ? t('folders.busy') : m;
			return false;
		}
	}

	async function toggle(dir: BrowseDir, on: boolean) {
		let done = true;
		if (on && dir.coverage === 'excluded') {
			done = await includePath(dir.path);
		} else if (on) {
			done = await addPath(dir.path);
		} else if (dir.folder !== null) {
			done = await stop(dir.folder, dir.path);
		} else if (dir.coverage === 'inside') {
			done = await excludePath(dir.path);
		}
		if (!done) version++;
	}

	async function openTree(d: Disk) {
		if (d.mount_point in trees) {
			delete trees[d.mount_point];
			return;
		}
		trees[d.mount_point] = null;
		try {
			trees[d.mount_point] = (await api.browse(d.mount_point)).dirs;
		} catch (e) {
			error = (e as Error).message;
			delete trees[d.mount_point];
		}
	}

	// Reload the open trees after a change.
	$effect(() => {
		void version;
		for (const mp of Object.keys(trees)) {
			api
				.browse(mp)
				.then((v) => {
					if (mp in trees) trees[mp] = v.dirs;
				})
				.catch(() => {});
		}
	});

	async function rescanAll() {
		try {
			await api.rescanFolders();
			message = t('folders.rescan_started');
			setTimeout(refresh, 500);
		} catch (e) {
			error = (e as Error).message;
		}
	}

	const diskName = (d: Disk) =>
		d.label || (d.mount_point === '/' ? t('folders.disk.system') : d.mount_point.split('/').pop());

	const badge = (f: Folder) =>
		f.scanning ? 'scanning' : (f.mode as 'pending' | 'watching' | 'polling' | 'offline');

	const folderPath = (key: number) => view?.folders.find((f) => f.id === key)?.path ?? '';

	function activityText(a: Activity): string {
		switch (a.phase) {
			case 'scanning':
				return t('folders.activity.scanning', {
					path: folderPath(a.key),
					files: count(a.stats.files),
					size: bytes(a.stats.bytes)
				});
			case 'watching':
				return t('folders.activity.watching', { path: folderPath(a.key), n: count(a.dirs) });
			case 'hashing':
				return t('folders.activity.hashing', {
					done: count(a.files_done),
					total: count(a.files_total),
					size: bytes(a.bytes_done),
					size_total: bytes(a.bytes_total)
				});
			case 'analysing':
				return t('folders.activity.analysing');
		}
	}

	const share = $derived.by(() => {
		const a = view?.activity;
		return a?.phase === 'hashing' && a.bytes_total ? a.bytes_done / a.bytes_total : null;
	});

	const used = (d: Disk) =>
		d.total_bytes && d.free_bytes !== null ? d.total_bytes - d.free_bytes : 0;
</script>

<svelte:head><title>{t('nav.sources')} · Gemello</title></svelte:head>

<div class="title">
	<div>
		<h1>{t('nav.sources')}</h1>
		<p class="sub">{t('sources.intro')}</p>
	</div>
	{#if view?.folders.length}
		<button onclick={rescanAll}>{t('folders.rescan_all')}</button>
	{/if}
</div>

{#if view?.activity}
	<section class="card activity" aria-live="polite">
		<span class="spinner" aria-hidden="true"></span>
		<div class="what">
			<span class="num">{activityText(view.activity)}</span>
			{#if share !== null}
				<div class="meter" title={percent(share, 1)}>
					<div style:width="{share * 100}%"></div>
				</div>
			{/if}
		</div>
	</section>
{:else if view?.last_analysis}
	<p class="hint idle">{t('folders.last_analysis', { when: ago(view.last_analysis) })}</p>
{/if}

{#if message}<p class="ok-line">✓ {message}</p>{/if}
{#if error}<p class="error">{error}</p>{/if}

<h2 class="section">{t('sources.indexed')}</h2>
<p class="hint lead">{t('sources.indexed_intro')}</p>
{#each machines as [node, vols] (node)}
	<h3 class="sub-section">
		{vols[0].remote ? '🖧' : '💻'}
		{node}
		{#if vols[0].remote}<a class="hint" href="/nodes">{t('sources.manage_node')}</a>{/if}
	</h3>
	<div class="card excl">
		{#each vols as v (v.id)}
			<div class="xrow">
				<span class="vicon" aria-hidden="true">{v.removable ? '🔌' : '💽'}</span>
				<div class="what">
					<span
						><b>{volName(v)}</b>
						<span class={['badge', v.online ? 'ok' : '']}
							>{v.online ? t('sources.online') : t('sources.offline')}</span
						></span
					>
					<span class="hint num">
						{#if v.mount_hint}<span class="mono">{v.mount_hint}</span> ·{/if}
						{t('common.files', { n: v.files })} · {bytes(v.bytes)}
						{#if v.dup_bytes}
							· <span class="dupt"
								>{t('sources.dup', {
									size: bytes(v.dup_bytes),
									pct: percent(v.dup_bytes, v.bytes)
								})}</span
							>
						{/if}
						{#if !v.online && v.last_seen}· {t('sources.seen', { when: ago(v.last_seen) })}{/if}
						{#if locals}
							{#if minSizeOf(locals, v.id)}
								· {t('sources.min', { size: bytes(minSizeOf(locals, v.id)) })}
							{/if}
							{#if files(ignoredIn(locals, { kind: 'volume', id: v.id }))}
								· {t('local.ignored', {
									n: files(ignoredIn(locals, { kind: 'volume', id: v.id })),
									size: bytes(size(ignoredIn(locals, { kind: 'volume', id: v.id })))
								})}
							{/if}
						{/if}
					</span>
				</div>
				<a class="button" href="/files?view=sizes">{t('sources.explore')}</a>
				<button onclick={() => settingsForm?.choose({ kind: 'volume', id: v.id }, volName(v))}
					>{t('sources.settings')}</button
				>
				{#if forgetting.includes(v.id)}
					<span class="badge pending">{t('sources.forgetting')}</span>
				{:else if !v.online && !v.remote}
					<button class="danger" onclick={() => forget(v)}>{t('sources.forget')}</button>
				{/if}
			</div>
		{/each}
	</div>
{:else}
	{#if volumes}<p class="hint">{t('sources.none')}</p>{/if}
{/each}

<LocalSettings
	bind:this={settingsForm}
	onchange={() => {
		refreshLocals();
		refreshVolumes();
	}}
/>

<h2 class="section">{t('sources.add')}</h2>
<p class="hint lead">{t('folders.disks_intro')}</p>
{#if disks}
	<div class="disks">
		{#each disks as d (d.mount_point)}
			<article class="card disk">
				<div class="head">
					<span class="icon" aria-hidden="true">{d.network ? '🌐' : d.removable ? '🔌' : '💽'}</span
					>
					<div class="who">
						<strong>{diskName(d)}</strong>
						<span class="mono hint">{d.mount_point} · {d.fs_type}</span>
					</div>
					{#if d.coverage === 'folder' || d.coverage === 'inside'}
						<span class="badge ok">{t('folders.disk.whole')}</span>
					{:else if d.coverage === 'contains'}
						<span class="badge acc">{t('folders.disk.partial')}</span>
					{:else}
						<span class="badge">{t('folders.disk.none')}</span>
					{/if}
				</div>
				{#if d.total_bytes}
					<div class="space">
						<div class="bar"><div style:width="{(used(d) / d.total_bytes) * 100}%"></div></div>
						<span class="num hint"
							>{t('folders.disk.space', {
								used: bytes(used(d)),
								total: bytes(d.total_bytes)
							})}</span
						>
					</div>
				{/if}
				<div class="actions">
					{#if d.coverage !== 'folder' && d.coverage !== 'inside'}
						<button class="primary" disabled={adding} onclick={() => addPath(d.mount_point)}
							>{t('folders.disk.add_whole')}</button
						>
					{/if}
					<button onclick={() => openTree(d)} aria-expanded={d.mount_point in trees}
						>{d.mount_point in trees
							? t('folders.disk.hide_tree')
							: t('folders.disk.choose')}</button
					>
				</div>
				{#if d.mount_point in trees}
					<div class="tree">
						{#if trees[d.mount_point] === null}
							<p class="hint">{t('common.loading')}</p>
						{:else if trees[d.mount_point]?.length}
							<ul>
								{#each trees[d.mount_point] ?? [] as c (c.path)}
									<FolderTree dir={c} {version} {toggle} />
								{/each}
							</ul>
						{:else}
							<p class="hint">{t('folders.no_subfolders')}</p>
						{/if}
					</div>
				{/if}
			</article>
		{/each}
	</div>
{/if}

<details class="other">
	<summary>{t('folders.other')}</summary>
	<form class="row" onsubmit={add}>
		<input
			class="mono"
			bind:value={path}
			placeholder="/home/…/Photos"
			spellcheck="false"
			autocomplete="off"
		/>
		<button class="primary" disabled={adding || !path.trim()}>
			{adding ? t('folders.adding') : t('folders.add')}
		</button>
	</form>
</details>

<h2 class="section">{t('folders.followed')}</h2>
{#if view}
	{#if view.folders.length}
		<div class="list">
			{#each view.folders as f (f.id)}
				<article class="card folder">
					<div class="head">
						<div class="path">
							<PathLabel path={f.path} online={f.mode !== 'offline'} />
						</div>
						<span class="badge {badge(f)}">{t(`folders.badge.${badge(f)}`)}</span>
						<button class="danger" onclick={() => stop(f.id, f.path)}>{t('folders.remove')}</button>
					</div>
					<p class="state hint">
						{#if f.scanning}
							<span class="num"
								>{t('folders.scanning', {
									files: count(f.scanning.files),
									size: bytes(f.scanning.bytes)
								})}</span
							>
						{:else if f.mode === 'polling'}
							{t('folders.mode.polling', {
								reason: t(`folders.reason.${f.reason ?? 'disabled'}`)
							})}
						{:else}
							{t(`folders.mode.${f.mode}`)}
						{/if}
						{#if f.pending}· {t('folders.pending', { n: f.pending })}{/if}
					</p>
					<p class="when hint num">
						{t('folders.last_scan', { when: ago(f.last_scan) })}
						{#if f.next_scan}· {t('folders.next_scan', { when: ago(f.next_scan) })}{/if}
						{#if f.dirs !== null}· {t('folders.dirs', { n: f.dirs })}{/if}
						{#if f.mode === 'watching' && f.watched}· {t('folders.watched', { n: f.watched })}{/if}
						{#if f.reason === 'too_many_dirs' && view.watch_budget}
							· {t('folders.budget', { n: count(view.watch_budget) })}
						{/if}
					</p>
					{#if f.last_error && !f.scanning}<p class="error small">⚠ {f.last_error}</p>{/if}
				</article>
			{/each}
		</div>
	{:else}
		<p class="card empty">{@html th('folders.none')}</p>
	{/if}
{/if}

<h2 class="section">{t('folders.exclusions')}</h2>
<p class="lead hint">{t('folders.exclusions_intro')}</p>
{#if excl?.exclusions.length}
	<div class="card excl">
		{#each excl.exclusions as p (p)}
			<div class="xrow">
				<span class="mono path">{p}</span>
				{#if excl.removing.includes(p)}
					<span class="badge pending">{t('folders.removing')}</span>
				{/if}
				<button onclick={() => includePath(p)}>{t('folders.include')}</button>
			</div>
		{/each}
	</div>
{:else if excl}
	<p class="hint">{t('folders.no_exclusions')}</p>
{/if}

{#if suggestions?.length}
	<h3 class="sub-section">{t('folders.suggestions')}</h3>
	<p class="lead hint">{t('folders.suggestions_intro')}</p>
	<div class="card excl">
		{#each suggestions as sg (sg.path)}
			<div class="xrow">
				<div class="what">
					<span class="mono path">{sg.path}</span>
					<span class="hint num"
						>{t(`folders.kind.${sg.kind}`)} · {bytes(sg.bytes)} · {t('common.files', {
							n: sg.files
						})}{#if sg.dup_bytes}{' · '}<span class="dupt"
								>{t('folders.sugg_dup', {
									size: bytes(sg.dup_bytes),
									pct: percent(sg.dup_bytes, sg.bytes)
								})}</span
							>{/if}</span
					>
				</div>
				<button onclick={() => excludePath(sg.path)}>{t('folders.exclude')}</button>
			</div>
		{/each}
	</div>
{/if}

<style>
	.vicon {
		font-size: 18px;
	}
	.sub-section a {
		font-weight: normal;
		font-size: 13px;
		margin-inline-start: 8px;
	}
	.sub-section {
		font-size: 14px;
		margin: 20px 0 4px;
	}
	.excl {
		padding: 4px 0;
	}
	.xrow {
		display: flex;
		align-items: center;
		gap: 10px;
		padding: 8px 16px;
		border-bottom: 1px solid var(--border);
	}
	.xrow:last-child {
		border-bottom: none;
	}
	.xrow .path {
		flex: 1;
		min-width: 0;
		overflow-wrap: anywhere;
		font-size: 13px;
	}
	.xrow .what {
		flex: 1;
	}
	.dupt {
		color: var(--dup);
	}
	.title {
		display: flex;
		align-items: flex-start;
		justify-content: space-between;
		gap: 16px;
	}
	.section {
		font-size: 16px;
		margin: 28px 0 4px;
	}
	.lead {
		margin: 0 0 12px;
	}
	.hint {
		color: var(--muted);
		font-size: 12.5px;
	}
	.idle {
		margin: 0 0 12px;
	}
	button.primary {
		background: var(--accent);
		border-color: var(--accent);
		color: #fff;
		font-weight: 600;
	}
	button:disabled {
		opacity: 0.5;
	}
	button.danger:hover {
		border-color: var(--dup);
		color: var(--dup);
	}
	.activity {
		display: flex;
		align-items: center;
		gap: 14px;
		border-color: var(--accent);
		margin-bottom: 8px;
	}
	.what {
		display: grid;
		gap: 6px;
		flex: 1;
		min-width: 0;
		overflow-wrap: anywhere;
	}
	.spinner {
		width: 16px;
		height: 16px;
		flex: none;
		border-radius: 50%;
		border: 2px solid var(--accent-soft);
		border-top-color: var(--accent);
		animation: spin 0.9s linear infinite;
	}
	@keyframes spin {
		to {
			transform: rotate(360deg);
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.spinner {
			animation: none;
		}
	}
	.meter,
	.bar {
		height: 6px;
		border-radius: 99px;
		background: var(--surface-2);
		overflow: hidden;
	}
	.meter div,
	.bar div {
		height: 100%;
		background: var(--accent);
		transition: width 0.4s;
	}
	.bar div {
		background: var(--muted);
		opacity: 0.6;
	}
	.ok-line {
		color: var(--ok);
	}
	.disks {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(100%, 360px), 1fr));
		gap: 10px;
		align-items: start;
	}
	.disk {
		display: grid;
		gap: 10px;
		min-width: 0;
	}
	.disk .head {
		display: flex;
		align-items: center;
		gap: 10px;
	}
	.icon {
		font-size: 20px;
	}
	.who {
		display: grid;
		flex: 1;
		min-width: 0;
		overflow-wrap: anywhere;
	}
	.space {
		display: grid;
		gap: 4px;
	}
	.actions {
		display: flex;
		gap: 8px;
		flex-wrap: wrap;
	}
	.actions button {
		padding: 4px 10px;
		font-size: 13px;
	}
	.tree {
		border-top: 1px solid var(--border);
		padding-top: 8px;
		max-height: 420px;
		overflow: auto;
	}
	.tree ul {
		list-style: none;
		margin: 0;
		padding: 0;
	}
	.other {
		margin-top: 14px;
	}
	.other summary {
		cursor: pointer;
		color: var(--muted);
	}
	.row {
		display: flex;
		gap: 8px;
		flex-wrap: wrap;
		margin-top: 8px;
	}
	.row input {
		flex: 1 1 280px;
		min-width: 0;
	}
	.list {
		display: grid;
		gap: 10px;
	}
	.folder .head {
		display: flex;
		align-items: center;
		gap: 12px;
	}
	.path {
		flex: 1;
		min-width: 0;
		font-weight: 600;
	}
	.folder p {
		margin: 6px 0 0;
	}
	.badge.watching {
		background: color-mix(in srgb, var(--ok) 14%, transparent);
		color: var(--ok);
	}
	.badge.scanning,
	.badge.pending {
		background: var(--accent-soft);
		color: var(--accent);
	}
	.badge.offline {
		background: var(--dup-soft);
		color: var(--dup);
	}
	.small {
		font-size: 12.5px;
	}
	@media (max-width: 640px) {
		.title {
			flex-direction: column;
		}
		.folder .head {
			flex-wrap: wrap;
		}
	}
</style>
