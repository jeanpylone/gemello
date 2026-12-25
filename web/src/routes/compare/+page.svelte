<script lang="ts">
	import { page } from '$app/state';
	import { api, type Comparison } from '#lib/api.ts';
	import { cart, toast } from '#lib/cart.svelte.ts';
	import { bytes, count, percent } from '#lib/format.ts';
	import { locale, t, th } from '#lib/i18n.svelte.ts';
	import PathLabel from '#lib/components/PathLabel.svelte';
	import FilePreview, { hasThumb } from '#lib/components/FilePreview.svelte';
	import {
		allDirs,
		buildTree,
		flatten,
		initiallyOpen,
		type CNode,
		type Side
	} from '#lib/compare-tree.ts';
	import { SvelteSet } from 'svelte/reactivity';
	import { tick } from 'svelte';

	const a = $derived(Number(page.url.searchParams.get('a')));
	const b = $derived(Number(page.url.searchParams.get('b')));
	const MAX_ROWS = 4000;

	let cmp = $state<Comparison | null>(null);
	let error = $state<string | null>(null);
	let diffOnly = $state(true);
	const open = new SvelteSet<string>();
	let current = $state(-1);
	let table = $state<HTMLElement | null>(null);
	/** The preview of the current file, both sides. */
	let previewing = $state(false);
	let thumbs = $state(localStorage.getItem('compare.thumbs') === '1');
	$effect(() => localStorage.setItem('compare.thumbs', thumbs ? '1' : '0'));

	$effect(() => {
		cmp = null;
		api
			.compare(a, b, 200_000)
			.then((c) => {
				cmp = c;
				if (!c) return;
				const d = c.counts;
				if (d.only_a + d.only_b + d.changed + d.moved + d.unverified === 0) diffOnly = false;
				open.clear();
				for (const p of initiallyOpen(buildTree(c.rows))) open.add(p);
			})
			.catch((e: Error) => (error = e.message));
	});

	const tree = $derived(cmp ? buildTree(cmp.rows) : null);
	const rows = $derived(tree ? flatten(tree, open, diffOnly, MAX_ROWS) : []);
	/** Rows that differ (files), for the overview and next / previous. */
	const marks = $derived(
		rows.flatMap((r, i) => (!r.dir && r.status && r.status !== 'same' ? [i] : []))
	);
	/** The overview, as in Meld: one lane per side, runs of rows of the same
	 * state merged; a side without the file shows a gap in its lane. */
	type Run = { lane: 'l' | 'r'; cls: string; from: number; to: number };
	const runs = $derived.by(() => {
		const out: Run[] = [];
		for (const lane of ['l', 'r'] as const) {
			let run: Run | null = null;
			rows.forEach((n, i) => {
				let cls = '';
				if (!n.dir && n.status && n.status !== 'same')
					cls = (lane === 'l' ? n.left : n.right) ? n.status : 'missing';
				if (run && run.cls === cls && run.to === i) run.to = i + 1;
				else {
					if (run && run.cls) out.push(run);
					run = { lane, cls, from: i, to: i + 1 };
				}
			});
			if (run && (run as Run).cls) out.push(run);
		}
		return out;
	});
	/** The part of the list in view, drawn on the overview. */
	let view = $state({ top: 0, height: 1 });
	function onScroll() {
		if (!table || !table.scrollHeight) return;
		view = {
			top: table.scrollTop / table.scrollHeight,
			height: Math.min(1, table.clientHeight / table.scrollHeight)
		};
	}
	$effect(() => {
		void rows.length;
		tick().then(onScroll);
	});
	/** A click on the overview brings that part of the list into view. */
	function onMap(e: MouseEvent) {
		if (!table) return;
		const box = (e.currentTarget as HTMLElement).getBoundingClientRect();
		const at = (e.clientY - box.top) / box.height;
		table.scrollTop = at * table.scrollHeight - table.clientHeight / 2;
	}
	const differs = $derived(
		cmp ? cmp.counts.only_a + cmp.counts.only_b + cmp.counts.changed + cmp.counts.moved : 0
	);
	/** Same content on both sides: one of them can go. */
	const twins = $derived(!!cmp && cmp.counts.only_a + cmp.counts.only_b + cmp.counts.changed === 0);

	function toggle(n: CNode) {
		if (open.has(n.path)) open.delete(n.path);
		else open.add(n.path);
	}
	function expandAll(on: boolean) {
		open.clear();
		if (on && tree) for (const p of allDirs(tree)) open.add(p);
	}
	function go(step: 1 | -1) {
		if (!marks.length) return;
		const next =
			step > 0
				? (marks.find((i) => i > current) ?? marks[0])
				: (marks.findLast((i) => i < current) ?? marks[marks.length - 1]);
		jump(next);
	}
	function jump(i: number) {
		current = i;
		table?.querySelector(`[data-row="${i}"]`)?.scrollIntoView({ block: 'nearest' });
	}
	function show(i: number) {
		const first = !previewing;
		previewing = true;
		jump(i);
		// The files above the preview, under the page header (once the page
		// has room below for it).
		if (first)
			tick().then(() => {
				if (table)
					window.scrollTo({ top: table.getBoundingClientRect().top + window.scrollY - 70 });
			});
	}
	/** Next or previous file, for the preview. */
	function step(dir: 1 | -1) {
		for (let i = current + dir; i >= 0 && i < rows.length; i += dir)
			if (!rows[i].dir) return jump(i);
	}
	const shown = $derived(previewing && rows[current] && !rows[current].dir ? rows[current] : null);
	/** A side of the file previewed, moved files included. */
	const sideOf = (n: CNode, s: 'l' | 'r'): Side | null =>
		(s === 'l' ? n.left : n.right) ??
		(n.status === 'moved' && (s === 'l' ? !n.left : !n.right) ? n.otherSide : null);
	const nameOf = (n: CNode, s: 'l' | 'r') =>
		n.status === 'moved' && n.other && (s === 'l' ? !n.left : !n.right) ? n.other : n.path;
	function onKey(e: KeyboardEvent) {
		const el = e.target as HTMLElement | null;
		if (el && ['INPUT', 'TEXTAREA', 'SELECT'].includes(el.tagName)) return;
		if (e.ctrlKey || e.metaKey) return;
		const k = e.key.toLowerCase();
		if (previewing) {
			if (k === 'escape') return (e.preventDefault(), (previewing = false));
			if (k === 'arrowright' || k === 'arrowdown') return (e.preventDefault(), step(1));
			if (k === 'arrowleft' || k === 'arrowup') return (e.preventDefault(), step(-1));
		}
		if (k === 'n' || (e.altKey && k === 'arrowdown')) (e.preventDefault(), go(1));
		else if (k === 'p' || (e.altKey && k === 'arrowup')) (e.preventDefault(), go(-1));
	}
	function swap() {
		location.search = `?a=${b}&b=${a}`;
	}
	async function keep(side: 'a' | 'b') {
		if (!cmp) return;
		try {
			const r = await api.cartAdd({
				kind: 'folders',
				entries: [cmp.a.entry_id, cmp.b.entry_id],
				keep: side === 'a' ? cmp.a.entry_id : cmp.b.entry_id
			});
			toast(
				r.added
					? t('cart.added', { size: bytes(r.bytes) })
					: t('cart.not_added', { reason: r.reason ?? '' }),
				!r.added
			);
			cart.refresh();
		} catch (e) {
			toast((e as Error).message, true);
		}
	}

	const date = (ns?: number) =>
		ns === undefined
			? ''
			: new Date(ns / 1e6).toLocaleString(locale(), { dateStyle: 'short', timeStyle: 'short' });
	/** The newer side of a changed file. */
	const newer = (n: CNode, side: 'l' | 'r') => {
		const [x, y] = [n.left?.mtime, n.right?.mtime];
		if (n.status !== 'changed' || x === undefined || y === undefined || x === y) return false;
		return side === 'l' ? x > y : y > x;
	};
	/** How a side shows: present only here, missing here, or the same on both. */
	function cls(n: CNode, here: Side | null, there: Side | null): string[] {
		if (!here) return ['missing'];
		if (n.dir) return [!there ? 'only' : n.diffs ? 'differs' : 'same'];
		if (n.status === 'moved') return ['moved'];
		if (n.status === 'only_a' || n.status === 'only_b') return ['only'];
		return [n.status ?? 'same'];
	}
	function title(n: CNode): string {
		if (n.status === 'moved' && n.other)
			return n.left
				? t('compare.moved_to', { path: n.other })
				: t('compare.moved_from', { path: n.other });
		return n.status ? t(`compare.status.${n.status}`) : '';
	}
</script>

{#snippet cell(n: CNode, here: Side | null, there: Side | null, side: 'l' | 'r', i: number)}
	<span class={['cell', ...cls(n, here, there)]} style:padding-inline-start="{n.depth * 18 + 8}px">
		{#if n.dir}
			<button class="tw" onclick={() => toggle(n)} aria-expanded={open.has(n.path)}
				>{open.has(n.path) ? '▾' : '▸'}</button
			>
		{:else}<span class="tw"></span>{/if}
		{#if thumbs && !n.dir && here?.id !== undefined && hasThumb(n.name)}
			<img
				class="mini"
				loading="lazy"
				src={api.thumbUrl(here.id)}
				alt=""
				onerror={(e) => ((e.currentTarget as HTMLImageElement).style.visibility = 'hidden')}
			/>
		{:else}
			<span class="icon" aria-hidden="true">{n.dir ? '📁' : '📄'}</span>
		{/if}
		{#if n.dir}
			<span class="name">{n.name}</span>
		{:else}
			<button class="name file" onclick={() => show(i)} title={t('compare.preview')}
				>{n.name}</button
			>
		{/if}
		{#if here}
			<span class="meta num">
				{#if n.dir && n.diffs && there}<span class="dcount">{n.diffs}</span>{/if}
				{bytes(here.size)}
				{#if !n.dir}<span class={[newer(n, side) && 'newer']}>{date(here.mtime)}</span>{/if}
			</span>
		{/if}
	</span>
{/snippet}

{#snippet paneSide(shown: CNode, s: 'l' | 'r', x: Side | null)}
	<div class="one">
		<div class="what">
			<span class="mono fname" title={nameOf(shown, s)}>{nameOf(shown, s)}</span>
			{#if x}<span class="muted num">{bytes(x.size)} · {date(x.mtime)}</span>{/if}
		</div>
		{#if x?.id !== undefined}
			<FilePreview
				id={x.id}
				name={nameOf(shown, s)}
				remote={!!cmp?.[s === 'l' ? 'a' : 'b'].remote}
			/>
		{:else}
			<p class="muted absent">{t('compare.absent')}</p>
		{/if}
	</div>
{/snippet}

<svelte:window onkeydown={onKey} />
<svelte:head><title>{t('compare.head_title')} · Gemello</title></svelte:head>

<h1>{t('compare.title')}</h1>
<p class="sub">{t('compare.intro')}</p>

{#if error}<p class="error">{error}</p>{/if}

{#if cmp}
	<div class="sides">
		<div class="card side">
			<span class="label">{t('compare.left')}</span>
			<PathLabel path={cmp.a.path} />
			<span class="num hint">{t('common.files', { n: cmp.a.files })} · {bytes(cmp.a.bytes)}</span>
		</div>
		<button class="swap" onclick={swap} title={t('compare.swap')} aria-label={t('compare.swap')}
			>⇄</button
		>
		<div class="card side">
			<span class="label">{t('compare.right')}</span>
			<PathLabel path={cmp.b.path} />
			<span class="num hint">{t('common.files', { n: cmp.b.files })} · {bytes(cmp.b.bytes)}</span>
		</div>
	</div>

	<div class="card coverage">
		<div class="cov-head">
			<span
				>{@html th('compare.coverage', {
					pct: percent(cmp.counts.a_bytes_in_b, cmp.a.bytes)
				})}</span
			>
		</div>
		<div class="bar" role="img" aria-label={t('compare.coverage_label')}>
			<span class="same" style:flex-grow={cmp.counts.same}></span>
			<span class="moved" style:flex-grow={cmp.counts.moved}></span>
			<span class="changed" style:flex-grow={cmp.counts.changed}></span>
			<span class="only" style:flex-grow={cmp.counts.only_a}></span>
		</div>
	</div>

	<div class="tools">
		<label class="check"
			><input type="checkbox" bind:checked={diffOnly} /> {t('compare.diff_only')}</label
		>
		<button onclick={() => expandAll(true)}>{t('compare.expand_all')}</button>
		<button onclick={() => expandAll(false)}>{t('compare.collapse_all')}</button>
		<label class="check"
			><input type="checkbox" bind:checked={thumbs} /> {t('compare.thumbs')}</label
		>
		<span class="grow"></span>
		<span class="muted num">{t('compare.differences', { n: differs })}</span>
		<button disabled={!marks.length} onclick={() => go(-1)} title={t('compare.prev')}
			><span class="k">P</span> ↑</button
		>
		<button disabled={!marks.length} onclick={() => go(1)} title={t('compare.next')}
			><span class="k">N</span> ↓</button
		>
	</div>
	{#if twins}
		<div class="keep">
			<button onclick={() => keep('a')}>{t('compare.keep_left')}</button>
			<button onclick={() => keep('b')}>{t('compare.keep_right')}</button>
		</div>
	{/if}

	<p class="hint tip">{t('compare.preview_hint')}</p>
	<div class={['meld', shown && 'split']}>
		<div class="card table" bind:this={table} onscroll={onScroll}>
			{#each rows as n, i (n.path + (n.left ? 'l' : '') + (n.right ? 'r' : ''))}
				<div class={['line', i === current && 'cur']} data-row={i} title={title(n)}>
					{@render cell(n, n.left, n.right, 'l', i)}
					<span class={['mid', !n.dir && n.status]}
						>{#if !n.dir && n.status && n.status !== 'same'}{n.status === 'moved'
								? '↷'
								: n.status === 'unverified'
									? '≈'
									: n.status === 'changed'
										? '≠'
										: n.status === 'only_a'
											? '◀'
											: '▶'}{/if}</span
					>
					{@render cell(n, n.right, n.left, 'r', i)}
				</div>
			{:else}
				<p class="empty">{t('compare.nothing')}</p>
			{/each}
			{#if rows.length >= MAX_ROWS || cmp.truncated}
				<p class="hint pad">{t('compare.too_many', { n: count(MAX_ROWS) })}</p>
			{/if}
		</div>
		<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
		<div class="map" aria-hidden="true" onclick={onMap}>
			{#each runs as m (m.lane + m.from)}
				<span
					class={['mark', m.lane, m.cls]}
					style:top="{(m.from / Math.max(rows.length, 1)) * 100}%"
					style:height="max(2px, {((m.to - m.from) / Math.max(rows.length, 1)) * 100}%)"
				></span>
			{/each}
			<span class="view" style:top="{view.top * 100}%" style:height="{view.height * 100}%"></span>
		</div>
	</div>
	{#if shown}
		<div class="room" aria-hidden="true"></div>
		<section class="card pane" aria-label={t('compare.preview')}>
			<header>
				<span class={['status', shown.status]}>{title(shown)}</span>
				<span class="grow"></span>
				<button onclick={() => step(-1)} title={t('compare.prev_file')}>←</button>
				<button onclick={() => step(1)} title={t('compare.next_file')}>→</button>
				<button onclick={() => (previewing = false)} title={t('compare.close')}>✕</button>
			</header>
			<div class="both">
				{#each ['l', 'r'] as const as s (s)}
					{@render paneSide(shown, s, sideOf(shown, s))}
				{/each}
			</div>
		</section>
	{/if}
{:else if !error}
	<p class="sub">{t('compare.comparing')}</p>
{/if}

<style>
	.sides {
		display: grid;
		grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr);
		gap: 12px;
		align-items: center;
		margin-bottom: 16px;
	}
	.side {
		display: grid;
		gap: 4px;
		min-width: 0;
	}
	.label {
		font-size: 12px;
		color: var(--muted);
		text-transform: uppercase;
		font-weight: 600;
	}
	.hint {
		color: var(--muted);
		font-size: 12.5px;
	}
	.swap {
		font-size: 18px;
		padding: 6px 10px;
	}
	.coverage {
		margin-bottom: 16px;
	}
	.cov-head {
		display: flex;
		gap: 10px;
		align-items: baseline;
		margin-bottom: 10px;
	}
	.cov-head :global(strong) {
		font-size: 24px;
		color: var(--ok);
		font-variant-numeric: tabular-nums;
		margin-inline-end: 4px;
	}
	.bar {
		display: flex;
		height: 12px;
		border-radius: 6px;
		overflow: hidden;
		background: var(--surface-2);
	}
	.bar span {
		flex-basis: 0;
	}
	.bar .same {
		background: var(--ok);
	}
	.bar .moved {
		background: color-mix(in oklab, var(--ok) 55%, var(--accent));
	}
	.bar .changed {
		background: var(--accent);
	}
	.bar .only {
		background: var(--dup);
	}
	.tools {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
		align-items: center;
		margin: 0 0 10px;
	}
	.grow {
		flex: 1;
	}
	.check {
		display: flex;
		gap: 6px;
		align-items: center;
		font-size: 13.5px;
	}
	.keep {
		display: flex;
		gap: 8px;
		margin: 0 0 10px;
	}
	.meld {
		display: grid;
		grid-template-columns: minmax(0, 1fr) 22px;
		gap: 6px;
	}
	.table {
		padding: 4px 0;
		max-height: calc(100vh - 220px);
		overflow: auto;
	}
	.map {
		position: relative;
		background: var(--surface-2);
		border-radius: 4px;
		max-height: calc(100vh - 220px);
	}
	.map {
		cursor: pointer;
		overflow: hidden;
	}
	.mark {
		position: absolute;
		width: calc(50% - 3px);
		background: var(--accent);
		pointer-events: none;
	}
	.mark.l {
		left: 2px;
	}
	.mark.r {
		right: 2px;
	}
	.mark.missing {
		background: none;
	}
	.view {
		position: absolute;
		left: 0;
		right: 0;
		border: 1px solid var(--text);
		border-radius: 3px;
		background: color-mix(in srgb, var(--text) 8%, transparent);
		opacity: 0.5;
		pointer-events: none;
	}
	.mark.only_a,
	.mark.only_b {
		background: #2e9d4a;
	}
	.mark.moved {
		background: #8a5cd0;
	}
	.mark.unverified {
		background: var(--muted);
	}
	.line {
		display: grid;
		grid-template-columns: minmax(0, 1fr) 26px minmax(0, 1fr);
		align-items: center;
		font-size: 13.5px;
		min-height: 26px;
	}
	.line:hover {
		background: var(--surface-2);
	}
	.line.cur {
		outline: 2px solid var(--accent);
		outline-offset: -2px;
	}
	.cell {
		display: flex;
		align-items: center;
		gap: 6px;
		min-width: 0;
		padding-inline-end: 10px;
	}
	.name {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		flex: 1;
		min-width: 0;
	}
	.meta {
		display: flex;
		gap: 8px;
		color: var(--muted);
		font-size: 12px;
		white-space: nowrap;
	}
	.meta .newer {
		color: var(--accent);
		font-weight: 600;
	}
	.dcount {
		background: var(--accent-soft);
		color: var(--accent);
		border-radius: 99px;
		padding: 0 6px;
	}
	.tw {
		width: 16px;
		flex: none;
		padding: 0;
		border: 0;
		background: none;
		color: var(--muted);
		cursor: pointer;
	}
	.icon {
		font-size: 13px;
	}
	.cell.same .name {
		color: var(--muted);
	}
	.cell.only .name,
	.cell.only .icon {
		color: #2e9d4a;
		font-weight: 600;
	}
	.cell.missing {
		opacity: 0.45;
	}
	.cell.missing .name {
		text-decoration: line-through;
	}
	.cell.changed .name {
		color: var(--accent);
		font-weight: 600;
	}
	.cell.moved .name {
		color: #8a5cd0;
		font-style: italic;
	}
	.cell.unverified .name {
		font-style: italic;
	}
	.cell.differs .name {
		font-weight: 600;
	}
	.mini {
		width: 28px;
		height: 22px;
		object-fit: cover;
		border-radius: 3px;
		flex: none;
		background: var(--surface-2);
	}
	.line {
		min-height: 26px;
	}
	button.file {
		border: 0;
		background: none;
		padding: 0;
		text-align: start;
		font: inherit;
		color: inherit;
		cursor: pointer;
	}
	button.file:hover {
		text-decoration: underline;
	}
	.tip {
		margin: 0 0 6px;
	}
	/* The preview takes the bottom of the screen, the files stay above. */
	.meld.split .table,
	.meld.split .map {
		max-height: calc(50vh - 30px);
	}
	/* Room to scroll the files up above the preview. */
	.room {
		height: 100vh;
	}
	.pane {
		position: fixed;
		inset-inline: 16px;
		bottom: 12px;
		max-width: 1400px;
		margin-inline: auto;
		display: flex;
		flex-direction: column;
		gap: 8px;
		height: calc(48vh - 12px);
		z-index: 30;
		box-shadow: 0 -6px 24px rgba(0, 0, 0, 0.12);
	}
	.pane header {
		display: flex;
		gap: 6px;
		align-items: center;
	}
	.pane .status {
		font-weight: 600;
		font-size: 13px;
	}
	.pane .status.changed {
		color: var(--accent);
	}
	.pane .status.moved {
		color: #8a5cd0;
	}
	.pane .status.only_a,
	.pane .status.only_b {
		color: #2e9d4a;
	}
	.both {
		flex: 1;
		min-height: 0;
		display: grid;
		grid-template-columns: 1fr 1fr;
		gap: 14px;
	}
	.one {
		display: flex;
		flex-direction: column;
		gap: 6px;
		min-width: 0;
		min-height: 0;
	}
	.one > :global(.preview) {
		flex: 1;
		min-height: 0;
	}
	.what {
		display: flex;
		gap: 10px;
		align-items: baseline;
		font-size: 12.5px;
		min-width: 0;
	}
	.fname {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		min-width: 0;
		flex: 1;
	}
	.absent {
		text-align: center;
		margin-top: 24px;
	}
	.mid {
		text-align: center;
		color: var(--muted);
		font-size: 12px;
	}
	.mid.changed {
		color: var(--accent);
	}
	.mid.only_a,
	.mid.only_b {
		color: #2e9d4a;
	}
	.mid.moved {
		color: #8a5cd0;
	}
	.k {
		font-family: var(--mono, monospace);
		font-size: 11px;
		border: 1px solid var(--border);
		border-radius: 4px;
		padding: 0 4px;
		margin-inline-end: 4px;
	}
	.empty {
		padding: 12px 16px;
		color: var(--muted);
	}
	.pad {
		padding: 8px 16px;
		margin: 0;
	}
	@media (max-width: 760px) {
		.sides {
			grid-template-columns: 1fr;
		}
		.meta {
			display: none;
		}
	}
</style>
