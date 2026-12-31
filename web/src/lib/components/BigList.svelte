<script lang="ts">
	import { untrack } from 'svelte';
	import { api, type BigFile, type BigRequest, type DeletedView } from '#lib/api.ts';
	import { cart, toast } from '#lib/cart.svelte.ts';
	import { bytes, count, percent } from '#lib/format.ts';
	import { locale, t, type Key } from '#lib/i18n.svelte.ts';
	import { tags } from '#lib/tags.svelte.ts';
	import FilePreview from './FilePreview.svelte';
	import PurgeDialog from './PurgeDialog.svelte';
	import Reveal from './Reveal.svelte';

	/**
	 * What takes room, as a list, biggest first: nothing is ticked to begin
	 * with; the bar at the bottom acts on what is ticked (delete, asked twice;
	 * or keep: not shown again). `files`: big files, a row per content;
	 * `folders`: folders of many small files; `deleted`: contents deleted on
	 * purpose, found again (loaded by the page: `deleted`).
	 */
	let {
		mode = 'files',
		deleted
	}: { mode?: 'files' | 'folders' | 'deleted'; deleted?: () => Promise<DeletedView> } = $props();
	const dirs = $derived(mode === 'folders');
	/** Per mode: what the texts talk about. */
	const says = $derived(
		dirs
			? ({
					intro: 'big.dirs_intro',
					summary: 'big.dirs_summary',
					hidden: 'big.dirs_hidden',
					empty: 'big.dirs_empty',
					selected: 'big.dirs_selected',
					added: 'big.dirs_added',
					refused: 'big.dirs_refused',
					delete: 'big.dirs_delete'
				} as const)
			: ({
					intro: mode === 'deleted' ? 'deleted.intro' : 'big.intro',
					summary: 'big.summary',
					hidden: 'big.hidden_system',
					empty: mode === 'deleted' ? 'deleted.none_back' : 'big.empty',
					selected: 'big.selected',
					added: 'big.added',
					refused: 'big.refused',
					delete: 'big.delete'
				} as const)
	);
	const GIB = 2 ** 30;
	const SIZES = $derived(
		dirs ? [GIB, 4 * GIB, 10 * GIB, 50 * GIB] : [100 << 20, GIB, 4 * GIB, 10 * GIB]
	);
	const KINDS = ['', 'video', 'archive', 'image', 'audio', 'other'] as const;
	const AGES = [0, 365, 3 * 365] as const;
	const PAGE = 100;

	let minSize = $state(untrack(() => SIZES[0]));
	let fileKind = $state<(typeof KINDS)[number]>('');
	let olderDays = $state<number>(0);
	let sort = $state<'size' | 'oldest'>('size');
	let system = $state(false);

	let files = $state<BigFile[]>([]);
	let total = $state(0);
	let totalBytes = $state(0);
	let hiddenSystem = $state(0);
	let loading = $state(false);
	let busy = $state(false);
	let picked = $state(new Set<string>());
	let open = $state<string | null>(null);
	let cursor = $state(0);
	let purging = $state(false);
	/** The last action, to undo it. */
	type Last = { kind: 'added'; grps: number[] } | { kind: 'kept'; entries: number[]; tag: number };
	let last = $state<Last | null>(null);

	const request = (offset: number, limit: number): BigRequest => ({
		min_size: minSize,
		file_kind: fileKind || undefined,
		older_days: olderDays || undefined,
		system,
		sort,
		offset,
		limit
	});

	async function load(more = false) {
		loading = true;
		try {
			if (deleted) {
				const d = await deleted();
				files = d.back;
				total = d.back.length;
				totalBytes = d.back_bytes;
				loading = false;
				return;
			}
			const l = await (dirs ? api.bigFolders : api.big)(
				more ? request(files.length, PAGE) : request(0, Math.max(PAGE, files.length))
			);
			files = more ? [...files, ...l.files] : l.files;
			total = l.total;
			totalBytes = l.total_bytes;
			hiddenSystem = l.hidden_system;
		} catch (e) {
			toast((e as Error).message, true);
		}
		loading = false;
	}

	export const reload = () => load();

	// Filters changed: from the top, nothing ticked.
	$effect(() => {
		void [minSize, fileKind, olderDays, sort, system];
		untrack(() => {
			files = [];
			picked = new Set();
			open = null;
			cursor = 0;
			load();
		});
	});

	const free = (f: BigFile) => !f.cart_grp;
	const chosen = $derived(files.filter((f) => picked.has(f.key) && free(f)));
	const chosenBytes = $derived(chosen.reduce((a, f) => a + f.size * f.copies.length, 0));
	const biggest = $derived(Math.max(1, ...files.map((f) => f.size * f.copies.length)));
	const selectable = $derived(files.filter(free));
	const allPicked = $derived(selectable.length > 0 && selectable.every((f) => picked.has(f.key)));

	function toggle(f: BigFile) {
		if (!free(f)) return;
		const p = new Set(picked);
		if (p.has(f.key)) p.delete(f.key);
		else p.add(f.key);
		picked = p;
	}
	function toggleAll() {
		picked = allPicked ? new Set() : new Set(selectable.map((f) => f.key));
	}

	async function purge() {
		if (busy || chosen.length === 0) return;
		busy = true;
		const grps: number[] = [];
		let freed = 0;
		let refused = 0;
		for (const f of chosen) {
			try {
				const r = await api.cartAdd({ kind: 'purge', entry: f.copies[0].entry_id });
				if (r.added && r.grp !== undefined) {
					grps.push(r.grp);
					freed += r.bytes;
				} else refused++;
			} catch {
				refused++;
			}
		}
		if (grps.length) {
			last = { kind: 'added', grps };
			toast(t(says.added, { n: grps.length, size: bytes(freed) }));
		}
		if (refused) toast(t(says.refused, { n: refused }), true);
		picked = new Set();
		cart.refresh();
		await load();
		busy = false;
	}

	async function keep() {
		if (busy || chosen.length === 0) return;
		busy = true;
		if (mode === 'deleted') {
			// Wanted again: no longer a deleted content.
			try {
				for (const f of chosen) if (f.hash) await api.forgetDeleted(f.hash);
				toast(t('deleted.forgotten'));
			} catch (e) {
				toast((e as Error).message, true);
			}
			picked = new Set();
			await load();
			busy = false;
			return;
		}
		try {
			await tags.load();
			const tag = tags.list.find((x) => x.builtin === 'keep');
			if (!tag) throw new Error('keep');
			const entries = chosen.map((f) => f.copies[0].entry_id);
			await api.tagApply(tag.id, entries, true);
			last = { kind: 'kept', entries, tag: tag.id };
			toast(t('big.kept', { n: entries.length }));
			picked = new Set();
			await load();
		} catch (e) {
			toast((e as Error).message, true);
		}
		busy = false;
	}

	async function takeOut(grp: number) {
		await api.cartRemove(grp).catch((e: Error) => toast(e.message, true));
		cart.refresh();
		await load();
	}

	async function undo() {
		const l = last;
		if (!l || busy) return;
		busy = true;
		try {
			if (l.kind === 'added') for (const g of l.grps) await api.cartRemove(g);
			else await api.tagApply(l.tag, l.entries, false);
			last = null;
			cart.refresh();
			toast(t('triage.undone'));
			await load();
		} catch (e) {
			toast((e as Error).message, true);
		}
		busy = false;
	}

	function onKey(e: KeyboardEvent) {
		const el = e.target as HTMLElement | null;
		if (e.ctrlKey || e.metaKey || e.altKey || purging) return;
		if (el && ['INPUT', 'TEXTAREA', 'SELECT', 'VIDEO', 'AUDIO', 'BUTTON'].includes(el.tagName))
			if (!(el.tagName === 'INPUT' && (el as HTMLInputElement).type === 'checkbox')) return;
		const k = e.key.toLowerCase();
		const f = files[cursor];
		if (k === 'arrowdown' || k === 'j') {
			e.preventDefault();
			cursor = Math.min(files.length - 1, cursor + 1);
			scrollTo(cursor);
		} else if (k === 'arrowup' || k === 'k') {
			e.preventDefault();
			cursor = Math.max(0, cursor - 1);
			scrollTo(cursor);
		} else if (k === ' ' && f) {
			e.preventDefault();
			toggle(f);
		} else if (k === 'enter' && f) {
			e.preventDefault();
			open = open === f.key ? null : f.key;
		} else if (k === 'delete' && chosen.length) {
			e.preventDefault();
			purging = true;
		} else if (k === 'g' && chosen.length) keep();
		else if (k === 'z') undo();
	}
	function scrollTo(i: number) {
		document.getElementById(`big-${i}`)?.scrollIntoView({ block: 'nearest' });
	}

	const day = (ns: number) =>
		new Date(ns / 1e6).toLocaleDateString(locale(), { dateStyle: 'medium' });
	const years = (ns: number) => Math.floor((Date.now() - ns / 1e6) / (365.25 * 86400e3));
	const dir = (p: string) => p.slice(0, Math.max(p.lastIndexOf('/'), p.lastIndexOf('\\')) + 1);
	const sizeLabel = (s: number) => t('triage.min', { size: bytes(s) });
	const disks = (f: BigFile) => [...new Set(f.copies.map((c) => c.volume))].join(', ');
</script>

<svelte:window onkeydown={onKey} />

<p class="intro muted">{t(says.intro)}</p>

{#if mode !== 'deleted'}
	<div class="bar">
		<label
			>{t('big.f.size')}
			<select bind:value={minSize}>
				{#each SIZES as s (s)}<option value={s}>{sizeLabel(s)}</option>{/each}
			</select></label
		>
		{#if !dirs}<label
				>{t('big.f.kind')}
				<select bind:value={fileKind}>
					{#each KINDS as k (k)}<option value={k}>{t(`big.kind.${k || 'all'}` as Key)}</option
						>{/each}
				</select></label
			>{/if}
		<label
			>{t('big.f.age')}
			<select bind:value={olderDays}>
				{#each AGES as a (a)}<option value={a}
						>{a === 0 ? t('big.any_age') : t('big.older', { n: a / 365 })}</option
					>{/each}
			</select></label
		>
		<label
			>{t('big.f.sort')}
			<select bind:value={sort}>
				<option value="size">{t('big.sort.size')}</option>
				<option value="oldest">{t('big.sort.oldest')}</option>
			</select></label
		>
		<label class="check"><input type="checkbox" bind:checked={system} /> {t('triage.system')}</label
		>
		<span class="sum">
			{t(says.summary, { n: total, size: bytes(totalBytes) })}
		</span>
	</div>
{:else if total}<p class="sum">{t(says.summary, { n: total, size: bytes(totalBytes) })}</p>{/if}
{#if hiddenSystem > 0 && !system}
	<p class="note muted">
		{t(says.hidden, { n: hiddenSystem })} ·
		<button class="link" onclick={() => (system = true)}>{t('big.show')}</button>
	</p>
{/if}

{#if files.length === 0}
	<div class="card empty">
		<p class="muted">{loading ? t(dirs ? 'big.dirs_loading' : 'triage.loading') : t(says.empty)}</p>
	</div>
{:else}
	<div class="table" role="grid" aria-rowcount={total}>
		<div class="row head" role="row">
			<span role="columnheader"
				><input
					type="checkbox"
					aria-label={t('big.select_all')}
					checked={allPicked}
					onchange={toggleAll}
				/></span
			>
			<span role="columnheader">{t(dirs ? 'big.kind1.folder' : 'big.col.file')}</span>
			<span role="columnheader" class="num">{t(dirs ? 'triage.files' : 'big.col.copies')}</span>
			<span role="columnheader" class="num">{t('big.col.size')}</span>
			<span role="columnheader" class="num"
				>{t(mode === 'deleted' ? 'deleted.date' : 'big.col.modified')}</span
			>
		</div>
		{#each files as f, i (f.key)}
			<div
				id="big-{i}"
				role="row"
				tabindex="-1"
				class={[
					'row',
					picked.has(f.key) && free(f) && 'picked',
					!free(f) && 'gone',
					cursor === i && 'cursor',
					open === f.key && 'opened'
				]}
				onclick={() => ((cursor = i), (open = open === f.key ? null : f.key))}
				onkeydown={() => {}}
			>
				<span role="gridcell">
					<input
						type="checkbox"
						aria-label={f.name}
						onclick={(e) => e.stopPropagation()}
						disabled={!free(f)}
						checked={picked.has(f.key) && free(f)}
						onchange={() => ((cursor = i), toggle(f))}
					/>
				</span>
				<span role="gridcell" class="file">
					<span class={['kind', f.kind]}>{t(`big.kind1.${f.kind}` as Key)}</span>
					<span class="names">
						<b class="name" title={f.name}>{f.name}</b>
						<span class="dir mono" title={f.copies[0]?.path}>{dir(f.copies[0]?.path ?? '')}</span>
						{#if f.elsewhere && f.size}<span class="muted small"
								>{t('big.elsewhere', { pc: percent(f.elsewhere, f.size) })}</span
							>{/if}
						{#if f.system}<span class="warn">⚠ {t('big.app_warning')}</span>{/if}
						{#if f.cart_grp}
							<span class="incart"
								>{t('big.in_cart')} ·
								<button class="link" onclick={(e) => (e.stopPropagation(), takeOut(f.cart_grp!))}
									>{t('big.take_out')}</button
								></span
							>
						{/if}
					</span>
				</span>
				<span role="gridcell" class="num" title={disks(f)}>
					{#if f.files !== undefined}{count(f.files)}{:else if f.copies.length > 1}<span
							class="badge">×{f.copies.length}</span
						>{:else}1{/if}
				</span>
				<span role="gridcell" class="num size">
					<b>{bytes(f.size * f.copies.length)}</b>
					<i class="meter"><i style:width="{((f.size * f.copies.length) / biggest) * 100}%"></i></i>
				</span>
				<span role="gridcell" class="num muted" title={day(f.mtime)}>
					{#if f.deleted}{day(f.deleted * 1e9)}{:else}{years(f.mtime) >= 1
							? t('big.years', { n: years(f.mtime) })
							: day(f.mtime)}{/if}
				</span>
			</div>
			{#if open === f.key}
				<div class="detail">
					<ul>
						{#each f.copies as c (c.entry_id)}
							<li>
								<span class="mono" dir="ltr">{c.path}</span><Reveal path={c.path} />
								<small class="muted">
									· {c.volume}{#if !c.online}
										· {t('big.offline')}{/if}</small
								>
								{#if c.system}<small class="warn"> · {t('big.app_warning')}</small>{/if}
							</li>
						{/each}
					</ul>
					{#if dirs}<a href="/files?node={f.copies[0].entry_id}">{t('big.open')} →</a
						>{:else}{#key f.key}
							<FilePreview
								id={(f.copies.find((c) => c.online) ?? f.copies[0]).entry_id}
								name={f.name}
								remote={(f.copies.find((c) => c.online) ?? f.copies[0]).remote}
							/>
						{/key}{/if}
				</div>
			{/if}
		{/each}
	</div>
	{#if files.length < total}
		<button class="more" disabled={loading} onclick={() => load(true)}
			>{t('big.more', { n: count(total - files.length) })}</button
		>
	{/if}
	<p class="keys muted">
		<span class="k">↑</span><span class="k">↓</span> · <span class="k">␣</span>
		{t('big.key_tick')} · <span class="k">↵</span>
		{t(dirs ? 'big.open' : 'big.key_open')}
	</p>
{/if}

{#if chosen.length > 0 || last}
	<div class="actionbar" role="toolbar">
		{#if chosen.length > 0}
			<span class="what">{t(says.selected, { n: chosen.length, size: bytes(chosenBytes) })}</span>
			<button class="purge" disabled={busy} onclick={() => (purging = true)}
				><span class="k">{t('purge.key')}</span>
				{t(mode === 'deleted' ? 'deleted.again' : says.delete)}</button
			>
			<button disabled={busy} onclick={keep}><span class="k">G</span> {t('big.keep')}</button>
			<button class="link" onclick={() => (picked = new Set())}>{t('big.clear')}</button>
		{/if}
		{#if last}
			<button disabled={busy} onclick={undo}><span class="k">Z</span> {t('triage.undo')}</button>
		{/if}
		{#if cart.count}<a class="cart" href="/operations">{t('triage.open_cart')} →</a>{/if}
	</div>
{/if}

{#if purging}
	<PurgeDialog
		files={chosen.map((f) => ({ name: f.name, size: f.size, copies: f.copies }))}
		folders={dirs}
		onconfirm={purge}
		onclose={() => (purging = false)}
	/>
{/if}

<style>
	.intro {
		margin: 4px 0 12px;
	}
	.bar {
		display: flex;
		flex-wrap: wrap;
		gap: 8px 16px;
		align-items: center;
		padding: 10px 12px;
		border: 1px solid var(--border);
		border-radius: 8px;
		background: var(--surface);
		font-size: 13px;
	}
	.bar label {
		display: flex;
		gap: 6px;
		align-items: center;
		color: var(--muted);
	}
	.bar select {
		font: inherit;
		color: var(--text);
	}
	.bar .check {
		color: var(--text);
	}
	.small {
		font-size: 12px;
	}
	.sum {
		margin-inline-start: auto;
		font-weight: 600;
	}
	.note {
		margin: 6px 2px 0;
		font-size: 13px;
	}
	.table {
		margin-top: 12px;
		border: 1px solid var(--border);
		border-radius: 8px;
		background: var(--surface);
		overflow: hidden;
	}
	.row {
		display: grid;
		grid-template-columns: 34px minmax(0, 1fr) 70px 150px 120px;
		gap: 10px;
		align-items: center;
		padding: 8px 12px;
		border-top: 1px solid var(--border);
		cursor: pointer;
		font-size: 13.5px;
	}
	.row.head {
		border-top: 0;
		background: var(--surface-2);
		color: var(--muted);
		font-size: 12px;
		cursor: default;
	}
	.row:not(.head):hover {
		background: var(--surface-2);
	}
	.row.cursor {
		box-shadow: inset 3px 0 0 var(--accent);
	}
	.row.picked {
		background: color-mix(in srgb, #e03131 7%, transparent);
	}
	.row.gone {
		opacity: 0.6;
	}
	.num {
		text-align: end;
		white-space: nowrap;
	}
	.file {
		display: flex;
		gap: 10px;
		align-items: center;
		min-width: 0;
	}
	.names {
		display: flex;
		flex-direction: column;
		min-width: 0;
	}
	.name,
	.dir {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.dir {
		color: var(--muted);
		font-size: 12px;
	}
	.kind {
		flex: none;
		width: 64px;
		text-align: center;
		font-size: 11px;
		font-weight: 600;
		border-radius: 4px;
		padding: 2px 0;
		background: var(--surface-2);
		color: var(--muted);
	}
	.kind.video {
		background: #f3e8ff;
		color: #7c3aed;
	}
	.kind.archive {
		background: #fff4e0;
		color: #b45309;
	}
	.kind.folder {
		background: var(--accent-soft);
		color: var(--accent);
	}
	.kind.image {
		background: #e0f2fe;
		color: #0369a1;
	}
	.kind.audio {
		background: #dcfce7;
		color: #15803d;
	}
	.warn {
		color: #b45309;
		font-size: 12px;
	}
	.incart {
		font-size: 12px;
		color: var(--accent);
	}
	.badge {
		font-weight: 600;
		padding: 1px 7px;
		border-radius: 99px;
		background: var(--accent-soft);
		color: var(--accent);
	}
	.size {
		display: flex;
		flex-direction: column;
		align-items: flex-end;
		gap: 3px;
	}
	.meter {
		display: block;
		width: 100%;
		height: 4px;
		border-radius: 2px;
		background: var(--surface-2);
	}
	.meter i {
		display: block;
		height: 100%;
		border-radius: 2px;
		background: #e8590c;
	}
	.detail {
		padding: 8px 16px 14px 56px;
		border-top: 1px dashed var(--border);
		background: var(--surface-2);
	}
	.detail ul {
		margin: 0 0 10px;
		padding-inline-start: 16px;
		font-size: 12.5px;
	}
	.more {
		margin-top: 10px;
	}
	.keys {
		font-size: 12px;
		margin: 10px 2px 80px;
	}
	.k {
		font:
			600 11px ui-monospace,
			monospace;
		border: 1px solid var(--border);
		border-bottom-width: 2px;
		border-radius: 4px;
		padding: 0 5px;
		color: var(--muted);
	}
	.actionbar {
		position: sticky;
		bottom: 12px;
		z-index: 5;
		display: flex;
		gap: 10px;
		align-items: center;
		margin-top: 12px;
		padding: 10px 14px;
		border: 1px solid var(--border);
		border-radius: 10px;
		background: var(--surface);
		box-shadow: 0 6px 24px rgba(0, 0, 0, 0.12);
	}
	.what {
		font-weight: 600;
	}
	.purge {
		background: #e03131;
		border-color: #e03131;
		color: white;
	}
	.purge .k {
		color: white;
		border-color: rgba(255, 255, 255, 0.6);
	}
	.cart {
		margin-inline-start: auto;
	}
</style>
