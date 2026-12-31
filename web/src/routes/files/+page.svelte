<script lang="ts">
	import { page } from '$app/state';
	import { goto } from '$app/navigation';
	import { untrack } from 'svelte';
	import {
		api,
		type FileItem,
		type FindHit,
		type FindTerm,
		type ListFilter,
		type Listing,
		type ListSort,
		type SavedSearch,
		type Summary,
		type TagOn,
		type Volume
	} from '#lib/api.ts';
	import { bytes, count, splitPath } from '#lib/format.ts';
	import { locale, t, type Key } from '#lib/i18n.svelte.ts';
	import { extLabel, fileKind } from '#lib/kinds.ts';
	import { tags } from '#lib/tags.svelte.ts';
	import FolderSizes from '#lib/components/FolderSizes.svelte';
	import EntryDetails from '#lib/components/EntryDetails.svelte';
	import BatchRename from '#lib/components/BatchRename.svelte';
	import TagChips from '#lib/components/TagChips.svelte';
	import { opsAllowed, queueOp } from '#lib/ops.ts';

	const PAGE = 200;

	// Where we are and what is shown, all in the address (back, reload, links).
	const params = $derived(page.url.searchParams);
	const node = $derived(Number(params.get('node')) || null);
	const sel = $derived(Number(params.get('sel')) || null);
	const filter = $derived<ListFilter>(
		(['dup', 'unique'] as const).find((f) => f === params.get('filter')) ?? 'all'
	);
	const sort = $derived<ListSort>(
		(['size', 'date'] as const).find((f) => f === params.get('sort')) ?? 'name'
	);
	/** A search (`?q=`), everywhere or inside folder `?in=`. */
	const q = $derived(params.get('q')?.trim() ?? '');
	const inside = $derived(Number(params.get('in')) || null);
	const searching = $derived(q !== '');
	/** The sizes of the folders of every disk, instead of one folder's list. */
	const sizes = $derived(params.get('view') === 'sizes' && !searching);
	function go(change: Record<string, string | number | null>, replace = false) {
		const u = new URL(page.url.href);
		for (const [k, v] of Object.entries(change)) {
			if (v === null || v === '' || v === 'all' || (k === 'sort' && v === 'name'))
				u.searchParams.delete(k);
			else u.searchParams.set(k, String(v));
		}
		goto(u, { replaceState: replace });
	}

	// The side bar: machines and their disks.
	let summary = $state<Summary | null>(null);
	api.summary().then((s) => (summary = s));
	$effect(() => void tags.load());
	type Machine = { name: string; remote: boolean; volumes: Volume[] };
	const vlabel = (v: Volume) => v.label ?? v.mount_hint ?? v.fs_uuid;
	const machines = $derived.by((): Machine[] => {
		const m = new Map<string, Machine>();
		for (const v of summary?.volumes ?? []) {
			if (v.root_entry === null) continue;
			const key = v.remote ? v.node : '';
			if (!m.has(key)) m.set(key, { name: v.node, remote: v.remote, volumes: [] });
			m.get(key)!.volumes.push(v);
		}
		return [...m.values()]
			.map((x) => ({ ...x, volumes: x.volumes.sort((a, b) => b.bytes - a.bytes) }))
			.sort((a, b) => Number(a.remote) - Number(b.remote) || a.name.localeCompare(b.name));
	});
	// No folder chosen: the largest disk of this machine.
	$effect(() => {
		if (node !== null || sizes || !summary) return;
		const first = machines[0]?.volumes.find((v) => v.online) ?? machines[0]?.volumes[0];
		if (first?.root_entry) untrack(() => go({ node: first.root_entry }, true));
	});

	// A new folder here (queued operation).
	let canOps = $state(false);
	opsAllowed().then((a) => (canOps = a));
	let newFolder = $state<string | null>(null);
	/** Renaming many files: those of the folder, or those found. */
	let renaming = $state<{ folder?: number; entries?: number[] } | null>(null);
	let opsCount = $state(0);
	api
		.ops()
		.then(
			(v) =>
				(opsCount = v.ops.filter((o) =>
					['proposed', 'queued', 'running'].includes(o.status)
				).length)
		)
		.catch(() => {});

	// Favourite folders, kept in this browser.
	type Fav = { id: number; name: string };
	const FAVS = 'gemello.favorites';
	let favs = $state<Fav[]>(JSON.parse(localStorage.getItem(FAVS) ?? '[]'));
	const isFav = $derived(node !== null && favs.some((f) => f.id === node));
	function toggleFav() {
		if (node === null || !listing) return;
		favs = isFav ? favs.filter((f) => f.id !== node) : [...favs, { id: node, name: folderName }];
		localStorage.setItem(FAVS, JSON.stringify(favs));
	}

	// Saved searches, kept by the hub; suggestions until there are some.
	let saved = $state<SavedSearch[] | null>(null);
	api
		.searches()
		.then((l) => (saved = l))
		.catch(() => (saved = []));
	const SUGGESTED: { name: Key; query: string }[] = [
		{ name: 'files.suggest.unbacked', query: 'type:image,video backup:no' },
		{ name: 'files.suggest.big_videos', query: 'type:video size>1G' },
		{ name: 'files.suggest.big_dups', query: 'dup:yes size>100M' },
		{ name: 'files.suggest.old', query: 'modified<2020 size>100M' }
	];
	async function storeSearches(list: SavedSearch[]) {
		try {
			await api.setSearches(list);
			saved = list;
		} catch (e) {
			failed = (e as Error).message;
		}
	}
	let naming = $state<string | null>(null);
	const isSaved = $derived(saved?.some((x) => x.query === q) ?? false);

	// The search box: what is typed, until it is sent.
	let typed = $state('');
	let here = $state(false);
	$effect(() => {
		typed = q;
		here = inside !== null;
	});
	let help = $state(false);
	function search(e?: Event) {
		e?.preventDefault();
		go({ view: null, q: typed.trim(), in: here && node !== null ? node : null, sel: null });
	}
	let terms = $state<FindTerm[]>([]);
	let more = $state(false);

	// The folder's contents, or what the search found.
	let listing = $state<Listing | null>(null);
	let items = $state<(FileItem | FindHit)[]>([]);
	const files = $derived(items.filter((i) => !i.dir).map((i) => i.entry_id));
	let failed = $state<string | null>(null);
	let loading = $state(false);
	let rowTags = $state<Record<string, TagOn[]>>({});
	async function find() {
		const want = { q, inside, sort };
		loading = true;
		try {
			const f = await api.find(q, { under: inside ?? undefined, sort, limit: 500 });
			if (want.q !== q || want.inside !== inside || want.sort !== sort) return;
			failed = null;
			terms = f.terms;
			more = f.more;
			items = f.hits;
			const ids = f.hits.map((i) => i.entry_id);
			rowTags = ids.length ? await api.tagsOf(ids) : {};
		} catch (e) {
			failed = (e as Error).message;
		} finally {
			loading = false;
		}
	}
	async function load(append = false) {
		if (searching) return find();
		if (node === null) return;
		const want = { node, sort, filter };
		loading = true;
		try {
			const l = await api.ls({
				...want,
				desc: false,
				offset: append ? items.length : 0,
				limit: PAGE
			});
			if (want.node !== node || want.sort !== sort || want.filter !== filter) return;
			failed = l ? null : t('files.not_analysed');
			listing = l;
			items = append ? [...items, ...(l?.items ?? [])] : (l?.items ?? []);
			const ids = (l?.items ?? []).map((i) => i.entry_id);
			if (ids.length) {
				const on = await api.tagsOf(ids);
				rowTags = append ? { ...rowTags, ...on } : on;
			} else if (!append) rowTags = {};
		} catch (e) {
			failed = (e as Error).message;
		} finally {
			loading = false;
		}
	}
	$effect(() => {
		void [node, sort, filter, q, inside];
		untrack(() => load());
	});

	const folderName = $derived(
		listing ? splitPath(listing.path.replace(/[/\\]$/, ''))[1] || listing.volume : ''
	);
	const crumbs = $derived.by(() => {
		if (!listing) return [];
		const all = listing.crumbs.map((c, i) => ({
			id: c.entry_id,
			name: i === 0 ? listing!.volume : c.name
		}));
		// Long ways down: the top, then the last two folders.
		return all.length > 4 ? [all[0], { id: -1, name: '…' }, ...all.slice(-2)] : all;
	});
	const current = $derived(listing && listing.crumbs.length === 0 ? listing.volume : folderName);
	const parent = $derived(listing?.crumbs.at(-1)?.entry_id ?? null);

	function open(it: FileItem) {
		if (it.dir) go({ node: it.entry_id, sel: it.entry_id, q: null, in: null });
		else go({ sel: it.entry_id }, true);
	}
	function onkey(e: KeyboardEvent) {
		if (sizes) return;
		if (e.target instanceof HTMLInputElement || e.target instanceof HTMLSelectElement) return;
		const at = items.findIndex((i) => i.entry_id === sel);
		if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
			e.preventDefault();
			const next =
				items[Math.max(0, Math.min(items.length - 1, at + (e.key === 'ArrowDown' ? 1 : -1)))];
			if (next) {
				go({ sel: next.entry_id }, true);
				document.getElementById(`row-${next.entry_id}`)?.focus();
			}
		} else if (e.key === 'Enter' && at >= 0 && items[at].dir) {
			e.preventDefault();
			open(items[at]);
		} else if (e.key === 'Backspace' && parent !== null && !searching) {
			e.preventDefault();
			go({ node: parent, sel: node });
		}
	}

	const day = (ns: number) =>
		new Date(ns / 1e6).toLocaleDateString(locale(), {
			day: 'numeric',
			month: 'short',
			year: 'numeric'
		});
	const FILTERS: ListFilter[] = ['all', 'dup', 'unique'];
	const SORTS: ListSort[] = ['name', 'size', 'date'];
	const volActive = (v: Volume) => !searching && !sizes && listing?.volume_id === v.id;
	const selHit = $derived(
		searching ? (items.find((i) => i.entry_id === sel) as FindHit | undefined) : undefined
	);
	const searchHref = (query: string) => `/files?${new URLSearchParams({ q: query })}`;
	const EXAMPLES = [
		'type:video',
		'type:image,video',
		'size>1G',
		'modified<2022',
		'dup:yes',
		'copies:1',
		'on:nas',
		'tag:family',
		'is:folder',
		'-tmp',
		'"two words"',
		'backup:no',
		'is:damaged',
		'taken:2023-07',
		'camera:canon',
		'artist:miles',
		'duration>10min',
		'place:yes'
	];
</script>

<svelte:window onkeydown={onkey} />

<div class="explorer">
	<nav class="side" aria-label={t('files.places')}>
		<section>
			<h2>{t('files.places')}</h2>
			{#if summary && machines.length === 0}
				<p class="muted small">{t('files.no_disk')} <a href="/folders">{t('nav.sources')}</a></p>
			{/if}
			{#each machines as m (m.name + m.remote)}
				<div class="machine">{m.remote ? m.name : t('files.this_machine', { name: m.name })}</div>
				{#each m.volumes as v (v.id)}
					<a
						href="/files?node={v.root_entry}"
						class={['place', { on: volActive(v), off: !v.online }]}
						title={v.mount_hint ?? undefined}
					>
						<span class="dot" aria-hidden="true"></span>
						<span class="label">{vlabel(v)}</span>
						<span class="meta">{v.online ? bytes(v.bytes) : t('files.offline')}</span>
					</a>
				{/each}
			{/each}
		</section>
		<section>
			<h2>{t('files.favorites')}</h2>
			{#each favs as f (f.id)}
				<a href="/files?node={f.id}" class={['place', { on: node === f.id }]}>
					<span class="star" aria-hidden="true">★</span>
					<span class="label">{f.name}</span>
				</a>
			{:else}
				<p class="muted small">{t('files.no_favorites')}</p>
			{/each}
		</section>
		<section>
			<h2>{t('files.saved')}</h2>
			{#if saved && saved.length}
				{#each saved as x, i (i)}
					<div class="saved">
						<a
							href={searchHref(x.query)}
							class={['place', { on: searching && q === x.query }]}
							title={x.query}
						>
							<span class="lens" aria-hidden="true">⌕</span>
							<span class="label">{x.name}</span>
						</a>
						<button
							class="forget"
							title={t('files.forget')}
							aria-label={t('files.forget')}
							onclick={() => storeSearches(saved!.filter((_, j) => j !== i))}>×</button
						>
					</div>
				{/each}
			{:else if saved}
				{#each SUGGESTED as x (x.query)}
					<a
						href={searchHref(x.query)}
						class={['place', 'suggested', { on: searching && q === x.query }]}
						title={x.query}
					>
						<span class="lens" aria-hidden="true">⌕</span>
						<span class="label">{t(x.name)}</span>
					</a>
				{/each}
			{/if}
		</section>
		{#if tags.list.length}
			<section>
				<h2>{t('files.tags')}</h2>
				{#each tags.list as tg (tg.id)}
					<a href="/tags?tag={tg.id}" class="place">
						<span class="dot" style:background={tags.color(tg)} aria-hidden="true"></span>
						<span class="label">{tags.label(tg)}</span>
						<span class="meta">{count(tg.contents + tg.folders)}</span>
					</a>
				{/each}
			</section>
		{/if}
		<section>
			<h2>{t('files.tools')}</h2>
			<a href="/cleanup" class="place"><span class="label">{t('files.tool_cleanup')}</span></a>
			<a href="/operations" class="place"
				><span class="label">{t('ops.title')}</span>{#if opsCount}<span class="meta"
						>{opsCount}</span
					>{/if}</a
			>
			<a href="/automations" class="place"><span class="label">{t('auto.title')}</span></a>
			<a href="/have" class="place"><span class="label">{t('have.title')}</span></a>
			<a href="/integrity" class="place"><span class="label">{t('integrity.title')}</span></a>
			<a href="/cleanup/empty" class="place"><span class="label">{t('nav.empty')}</span></a>
			<a href="/cleanup/deleted" class="place"><span class="label">{t('nav.deleted')}</span></a>
		</section>
	</nav>

	<main class="list">
		<form class="searchbar" role="search" onsubmit={search}>
			<input
				type="search"
				bind:value={typed}
				placeholder={t('files.search_placeholder')}
				aria-label={t('files.search')}
			/>
			{#if node !== null}
				<label class="scope"
					><input type="checkbox" bind:checked={here} />
					{t('files.search_here')}</label
				>
			{/if}
			<button type="submit">{t('files.search')}</button>
			<button
				type="button"
				class="icon"
				aria-expanded={help}
				title={t('files.help')}
				aria-label={t('files.help')}
				onclick={() => (help = !help)}>?</button
			>
		</form>
		{#if help}
			<div class="help">
				<p>{t('files.help_intro')}</p>
				<ul>
					{#each EXAMPLES as ex (ex)}
						<li>
							<button
								type="button"
								class="ex"
								onclick={() => (typed = `${typed.trim()} ${ex}`.trim())}><code>{ex}</code></button
							>
							<span class="muted">{t(`files.help.${EXAMPLES.indexOf(ex)}` as Key)}</span>
						</li>
					{/each}
				</ul>
			</div>
		{/if}
		{#snippet views()}
			<div class="seg" role="group" aria-label={t('files.view')}>
				<button aria-pressed={!sizes} onclick={() => go({ view: null, order: null })}
					>{t('files.view.list')}</button
				>
				<button aria-pressed={sizes} onclick={() => go({ view: 'sizes', sel: null })}
					>{t('files.tool_sizes')}</button
				>
			</div>
		{/snippet}
		{#if searching}
			<div class="toolbar">
				<div class="terms">
					<a class="back" href="/files?node={inside ?? node ?? ''}">← {t('files.back')}</a>
					{#each terms as term, i (i)}
						<span
							class={['term', { bad: term.error }]}
							title={term.error ? t(`files.term.${term.error}` as Key) : undefined}
							>{term.text}{#if term.error}
								· {t(`files.term.${term.error}` as Key)}{/if}</span
						>
					{/each}
					{#if inside !== null}<span class="term">{t('files.in_folder')}</span>{/if}
				</div>
				{#if naming !== null}
					<form
						class="naming"
						onsubmit={(e) => {
							e.preventDefault();
							if (naming?.trim())
								storeSearches([...(saved ?? []), { name: naming.trim(), query: q }]);
							naming = null;
						}}
					>
						<!-- svelte-ignore a11y_autofocus -->
						<input bind:value={naming} aria-label={t('files.save_name')} autofocus />
						<button type="submit">{t('files.save_ok')}</button>
					</form>
				{:else if !isSaved}
					<button onclick={() => (naming = q)}>{t('files.save')}</button>
				{/if}
				{#if canOps && files.length > 1}
					<button onclick={() => (renaming = { entries: files })}>{t('rename.open')}</button>
				{/if}
				<label class="sort">
					<span>{t('files.sort')}</span>
					<select value={sort} onchange={(e) => go({ sort: e.currentTarget.value }, true)}>
						{#each SORTS as s (s)}
							<option value={s}>{t(`files.sort.${s}` as Key)}</option>
						{/each}
					</select>
				</label>
			</div>
			<p class="note">
				{more ? t('files.found_more', { n: items.length }) : t('files.found', { n: items.length })}
			</p>
		{:else if sizes}
			<div class="toolbar">{@render views()}</div>
			<FolderSizes />
		{:else}
			<div class="toolbar">
				{@render views()}
				<ol class="crumbs" aria-label={t('files.where_am_i')}>
					{#each crumbs as c (c.id)}
						<li>
							{#if c.id < 0}<span title={listing?.path}>{c.name}</span>{:else}<a
									href="/files?node={c.id}&sel={node}">{c.name}</a
								>{/if}
						</li>
					{/each}
					<li aria-current="page"><b>{current}</b></li>
				</ol>
				<button
					class={['icon', { on: isFav }]}
					onclick={toggleFav}
					title={isFav ? t('files.unstar') : t('files.star')}
					aria-label={isFav ? t('files.unstar') : t('files.star')}
					aria-pressed={isFav}>{isFav ? '★' : '☆'}</button
				>
				{#if canOps && node !== null}
					{#if newFolder !== null}
						<form
							class="naming"
							onsubmit={(e) => {
								e.preventDefault();
								const name = newFolder?.trim();
								newFolder = null;
								if (name && node !== null)
									queueOp({ kind: 'mkdir', dest: node, name }, () => load());
							}}
						>
							<!-- svelte-ignore a11y_autofocus -->
							<input bind:value={newFolder} aria-label={t('ops.folder_name')} autofocus />
							<button type="submit">{t('ops.create')}</button>
						</form>
					{:else}
						<button onclick={() => (newFolder = '')} title={t('ops.mkdir')}
							>+ {t('ops.mkdir')}</button
						>
						{#if files.length}
							<button onclick={() => (renaming = { folder: node })}>{t('rename.open')}</button>
						{/if}
					{/if}
				{/if}
				<div class="seg" role="group" aria-label={t('files.filter')}>
					{#each FILTERS as f (f)}
						<button aria-pressed={filter === f} onclick={() => go({ filter: f }, true)}
							>{t(`files.filter.${f}` as Key)}</button
						>
					{/each}
				</div>
				<label class="sort">
					<span>{t('files.sort')}</span>
					<select value={sort} onchange={(e) => go({ sort: e.currentTarget.value }, true)}>
						{#each SORTS as s (s)}
							<option value={s}>{t(`files.sort.${s}` as Key)}</option>
						{/each}
					</select>
				</label>
			</div>
		{/if}
		{#if listing && !searching && !sizes}
			<p class="note">
				{t('files.items', { n: listing.total })}
				{#if !listing.online && !listing.remote}
					· <span class="off">{t('files.offline_note')}</span>
				{/if}
				{#if listing.truncated}
					· {t('files.truncated', { n: count(50000) })}
				{/if}
				<span class="legend">
					<span class="badge dup">×2</span>
					{t('files.legend_dup')}
					<span class="badge unique">{t('files.unique')}</span>
					{t('files.legend_unique')}
				</span>
			</p>
		{/if}

		{#if sizes}
			<!-- the sizes above -->
		{:else if failed}
			<p class="empty">{failed}</p>
		{:else if searching && items.length === 0 && !loading}
			<p class="empty">{t('files.found_none')}</p>
		{:else if !searching && listing && items.length === 0}
			<p class="empty">{filter === 'all' ? t('files.empty') : t('files.empty_filter')}</p>
		{:else}
			<div class="table" role="grid" aria-label={current} aria-busy={loading}>
				<div class="row head" role="row">
					<span role="columnheader">{t('files.col.name')}</span>
					<span role="columnheader" class="num">{t('files.col.size')}</span>
					<span role="columnheader">{t('files.col.date')}</span>
					<span role="columnheader">{t('files.col.copies')}</span>
				</div>
				{#each items as it (it.entry_id)}
					<button
						id="row-{it.entry_id}"
						class={[
							'row',
							{
								on: sel === it.entry_id,
								off: 'path' in it ? !it.online && !it.remote : listing && !listing.online
							}
						]}
						role="row"
						onclick={() => open(it)}
					>
						<span role="gridcell" class="name">
							{#if it.dir}
								<svg class="folder" viewBox="0 0 18 18" aria-hidden="true"
									><path
										d="M2 4.5h5l1.5 1.5H16v8.5a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1z"
										fill="var(--accent-soft)"
										stroke="var(--accent)"
										stroke-width="1.2"
									/></svg
								>
							{:else}
								<span class="ext k-{fileKind(it.name)}">{extLabel(it.name) || '·'}</span>
							{/if}
							{#if 'path' in it}
								<span class="hit"><span class="label">{it.name}</span><small>{it.path}</small></span
								>
							{:else}
								<span class="label">{it.name}</span>
							{/if}
							{#if rowTags[it.entry_id]?.length}
								<span class="chips"><TagChips on={rowTags[it.entry_id]} /></span>
							{/if}
						</span>
						<span role="gridcell" class="num">{bytes(it.size)}</span>
						<span role="gridcell" class="muted">{day(it.mtime)}</span>
						<span role="gridcell" class="copies">
							{#if it.dir}
								{#if it.dup_bytes}
									<span class="duptext">{t('files.dup_in', { size: bytes(it.dup_bytes) })}</span>
								{/if}
							{:else if it.copies === 1}
								<span class="badge unique">{t('files.unique')}</span>
							{:else if it.copies && it.copies > 1}
								<span class="badge dup">×{it.copies}</span>
								<span class="where">{it.elsewhere?.join(', ') ?? ''}</span>
							{/if}
						</span>
					</button>
				{/each}
			</div>
			{#if !searching && listing && items.length < listing.total}
				<button class="more" onclick={() => load(true)} disabled={loading}
					>{t('files.more', { n: Math.min(PAGE, listing.total - items.length) })}</button
				>
			{/if}
		{/if}
	</main>

	{#if !sizes}<aside class="pane" aria-label={t('files.details')}>
			{#if sel}
				<EntryDetails id={sel} folder={selHit?.parent} onchange={() => load()} />
			{:else}
				<p class="muted pick">{t('files.pick')}</p>
			{/if}
		</aside>{/if}
</div>

{#if renaming}
	<BatchRename {...renaming} onclose={() => (renaming = null)} ondone={() => load()} />
{/if}

<style>
	.explorer {
		display: flex;
		flex-wrap: wrap;
		align-items: flex-start;
		min-height: calc(100vh - 60px);
	}
	.side {
		flex: 1 1 200px;
		max-width: 250px;
		padding: 12px 8px;
		border-inline-end: 1px solid var(--border);
		align-self: stretch;
		display: flex;
		flex-direction: column;
		gap: 14px;
		font-size: 13px;
	}
	.side h2 {
		margin: 0 0 4px;
		padding: 0 10px;
		font-size: 11px;
		font-weight: 600;
		text-transform: uppercase;
		letter-spacing: 0.04em;
		color: var(--muted);
	}
	.machine {
		padding: 6px 10px 2px;
		font-size: 12px;
		font-weight: 600;
	}
	.place {
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 5px 10px;
		border-radius: 6px;
		color: inherit;
		text-decoration: none;
	}
	.place:hover {
		background: var(--surface-2);
	}
	.place.on {
		background: var(--accent-soft);
		font-weight: 600;
	}
	.place.off {
		color: var(--muted);
	}
	.place .dot {
		width: 8px;
		height: 8px;
		border-radius: 50%;
		flex: none;
		background: var(--accent);
	}
	.place.off .dot {
		background: var(--muted);
		opacity: 0.6;
	}
	.place .star {
		color: #c58a00;
		font-size: 12px;
	}
	.place .label {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.place .meta {
		font-size: 11px;
		color: var(--muted);
	}
	.small {
		font-size: 12px;
		padding: 0 10px;
		margin: 0;
	}
	.list {
		flex: 999 1 520px;
		min-width: 0;
		padding: 0 0 24px;
	}
	.toolbar {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 10px;
		padding: 10px 16px;
		border-bottom: 1px solid var(--border);
		background: var(--surface);
	}
	.crumbs {
		flex: 1 1 260px;
		min-width: 0;
		display: flex;
		flex-wrap: wrap;
		gap: 4px;
		margin: 0;
		padding: 0;
		list-style: none;
		color: var(--muted);
	}
	.crumbs li:not(:last-child)::after {
		content: '›';
		margin-inline-start: 4px;
		color: var(--muted);
	}
	.crumbs a {
		color: var(--muted);
		text-decoration: none;
	}
	.crumbs a:hover {
		color: var(--accent);
		text-decoration: underline;
	}
	.crumbs b {
		color: var(--text);
	}
	.icon {
		padding: 4px 9px;
		font-size: 15px;
		line-height: 1;
	}
	.icon.on {
		color: #c58a00;
	}
	.seg {
		display: flex;
		border: 1px solid var(--border);
		border-radius: 8px;
		overflow: hidden;
	}
	.seg button {
		border: none;
		border-radius: 0;
		padding: 5px 12px;
		font-size: 12px;
	}
	.seg button[aria-pressed='true'] {
		background: var(--text);
		color: var(--surface);
	}
	.sort {
		display: flex;
		align-items: center;
		gap: 6px;
		font-size: 12px;
		color: var(--muted);
	}
	.sort select {
		padding: 4px 8px;
		font-size: 12px;
	}
	.note {
		display: flex;
		flex-wrap: wrap;
		gap: 6px;
		align-items: center;
		margin: 0;
		padding: 8px 16px;
		font-size: 12px;
		color: var(--muted);
	}
	.note .off {
		color: var(--text);
	}
	.legend {
		margin-inline-start: auto;
		display: inline-flex;
		align-items: center;
		gap: 6px;
	}
	.table {
		padding: 0 8px;
		overflow-x: auto;
	}
	.row {
		display: grid;
		grid-template-columns: minmax(0, 1fr) 90px 120px minmax(120px, 200px);
		gap: 12px;
		align-items: center;
		width: 100%;
		min-width: 600px;
		min-height: 36px;
		padding: 4px 10px;
		border: none;
		border-bottom: 1px solid var(--border);
		border-radius: 0;
		background: transparent;
		text-align: start;
		font-size: 13px;
	}
	.row.head {
		min-height: 30px;
		font-size: 11px;
		font-weight: 600;
		text-transform: uppercase;
		letter-spacing: 0.04em;
		color: var(--muted);
	}
	button.row:hover {
		background: var(--surface-2);
	}
	button.row.on {
		background: var(--accent-soft);
	}
	button.row.off {
		opacity: 0.65;
	}
	button.row:focus-visible {
		outline: 2px solid var(--accent);
		outline-offset: -2px;
	}
	.name {
		display: flex;
		align-items: center;
		gap: 10px;
		min-width: 0;
	}
	.name .label {
		flex: 0 1 auto;
		min-width: 6ch;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-weight: 500;
	}
	.chips {
		display: flex;
		gap: 4px;
		min-width: 0;
		flex: 0 100 auto;
		overflow: hidden;
	}
	.folder {
		width: 18px;
		height: 18px;
		flex: none;
	}
	.num {
		text-align: end;
		font-variant-numeric: tabular-nums;
	}
	.ext {
		flex: none;
		width: 38px;
		padding: 2px 0;
		border-radius: 4px;
		text-align: center;
		font: 600 9px var(--mono);
		background: var(--surface-2);
		color: var(--muted);
	}
	.k-video {
		background: #fde7d9;
		color: #9a3412;
	}
	.k-image {
		background: #dcf2e4;
		color: #166534;
	}
	.k-audio {
		background: #fdf2c9;
		color: #854d0e;
	}
	.k-archive {
		background: #ece6fb;
		color: #5b21b6;
	}
	.k-doc {
		background: #e3ebfb;
		color: #1e40af;
	}
	.k-disk,
	.k-code {
		background: #eceef1;
		color: #3d444d;
	}
	@media (prefers-color-scheme: dark) {
		.ext {
			filter: brightness(0.8) saturate(0.9);
		}
	}
	.copies {
		display: flex;
		align-items: center;
		gap: 6px;
		min-width: 0;
	}
	.badge {
		flex: none;
		font-size: 11px;
		font-weight: 700;
		padding: 1px 7px;
		border-radius: 10px;
		white-space: nowrap;
	}
	.badge.dup {
		background: var(--dup-soft);
		color: var(--dup-strong);
	}
	.badge.unique {
		background: var(--unique-soft);
		color: var(--unique);
		font-weight: 600;
	}
	.where,
	.duptext {
		font-size: 11px;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.where {
		color: var(--muted);
	}
	.duptext {
		color: var(--dup-strong);
	}
	.more {
		margin: 12px 16px;
	}
	.pane {
		flex: 1 1 300px;
		max-width: 380px;
		min-width: 280px;
		align-self: stretch;
		padding: 16px;
		border-inline-start: 1px solid var(--border);
		background: var(--surface);
		position: sticky;
		top: 0;
	}
	@media (max-width: 1100px) {
		.pane {
			max-width: none;
			position: static;
			border-inline-start: none;
			border-top: 1px solid var(--border);
		}
	}
	.searchbar {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
		padding: 10px 16px;
		border-bottom: 1px solid var(--border);
		background: var(--surface);
	}
	.searchbar input[type='search'] {
		flex: 1 1 280px;
		min-width: 0;
		font-family: var(--mono);
		font-size: 13px;
	}
	.scope {
		display: flex;
		align-items: center;
		gap: 6px;
		font-size: 12px;
		color: var(--muted);
	}
	.help {
		padding: 10px 16px;
		border-bottom: 1px solid var(--border);
		background: var(--surface-2);
		font-size: 12px;
	}
	.help p {
		margin: 0 0 6px;
	}
	.help ul {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(300px, 1fr));
		gap: 4px 16px;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.help li {
		display: flex;
		align-items: baseline;
		gap: 8px;
	}
	.ex {
		padding: 1px 6px;
		font-size: 12px;
	}
	.terms {
		flex: 1 1 300px;
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 6px;
		min-width: 0;
	}
	.back {
		margin-inline-end: 6px;
		font-size: 13px;
	}
	.term {
		padding: 2px 8px;
		border-radius: 10px;
		background: var(--accent-soft);
		font: 12px var(--mono);
	}
	.term.bad {
		background: var(--dup-soft);
		color: var(--dup-strong);
		text-decoration: line-through;
	}
	.naming {
		display: flex;
		gap: 6px;
	}
	.hit {
		display: flex;
		flex-direction: column;
		min-width: 0;
	}
	.hit small {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: 11px;
		color: var(--muted);
		direction: ltr;
	}
	.saved {
		display: flex;
		align-items: center;
	}
	.saved .place {
		flex: 1;
		min-width: 0;
	}
	.forget {
		border: none;
		background: none;
		padding: 2px 6px;
		color: var(--muted);
		opacity: 0;
	}
	.saved:hover .forget,
	.forget:focus-visible {
		opacity: 1;
	}
	.lens {
		color: var(--muted);
		font-size: 13px;
	}
	.suggested .label {
		color: var(--muted);
	}
	.pick {
		margin-top: 40px;
		text-align: center;
		line-height: 1.5;
	}
</style>
