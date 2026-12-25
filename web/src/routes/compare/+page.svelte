<script lang="ts">
	import { page } from '$app/state';
	import { api, type Comparison } from '#lib/api.ts';
	import { cart, toast } from '#lib/cart.svelte.ts';
	import { bytes, count, percent } from '#lib/format.ts';
	import { locale, t, th } from '#lib/i18n.svelte.ts';
	import PathLabel from '#lib/components/PathLabel.svelte';
	import {
		allDirs,
		buildTree,
		flatten,
		initiallyOpen,
		type CNode,
		type Side
	} from '#lib/compare-tree.ts';
	import { SvelteSet } from 'svelte/reactivity';

	const a = $derived(Number(page.url.searchParams.get('a')));
	const b = $derived(Number(page.url.searchParams.get('b')));
	const MAX_ROWS = 4000;

	let cmp = $state<Comparison | null>(null);
	let error = $state<string | null>(null);
	let diffOnly = $state(true);
	const open = new SvelteSet<string>();
	let current = $state(-1);
	let table = $state<HTMLElement | null>(null);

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
		table?.querySelector(`[data-row="${i}"]`)?.scrollIntoView({ block: 'center' });
	}
	function onKey(e: KeyboardEvent) {
		const el = e.target as HTMLElement | null;
		if (el && ['INPUT', 'TEXTAREA', 'SELECT'].includes(el.tagName)) return;
		if (e.ctrlKey || e.metaKey) return;
		const k = e.key.toLowerCase();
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

{#snippet cell(n: CNode, here: Side | null, there: Side | null, side: 'l' | 'r')}
	<span class={['cell', ...cls(n, here, there)]} style:padding-inline-start="{n.depth * 18 + 8}px">
		{#if n.dir}
			<button class="tw" onclick={() => toggle(n)} aria-expanded={open.has(n.path)}
				>{open.has(n.path) ? '▾' : '▸'}</button
			>
		{:else}<span class="tw"></span>{/if}
		<span class="icon" aria-hidden="true">{n.dir ? '📁' : '📄'}</span>
		<span class="name">{n.name}</span>
		{#if here}
			<span class="meta num">
				{#if n.dir && n.diffs && there}<span class="dcount">{n.diffs}</span>{/if}
				{bytes(here.size)}
				{#if !n.dir}<span class={[newer(n, side) && 'newer']}>{date(here.mtime)}</span>{/if}
			</span>
		{/if}
	</span>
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

	<div class="meld">
		<div class="card table" bind:this={table}>
			{#each rows as n, i (n.path + (n.left ? 'l' : '') + (n.right ? 'r' : ''))}
				<div class={['line', i === current && 'cur']} data-row={i} title={title(n)}>
					{@render cell(n, n.left, n.right, 'l')}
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
					{@render cell(n, n.right, n.left, 'r')}
				</div>
			{:else}
				<p class="empty">{t('compare.nothing')}</p>
			{/each}
			{#if rows.length >= MAX_ROWS || cmp.truncated}
				<p class="hint pad">{t('compare.too_many', { n: count(MAX_ROWS) })}</p>
			{/if}
		</div>
		<div class="map" aria-hidden="true">
			{#each marks as m (m)}
				<button
					tabindex="-1"
					class={['mark', rows[m].status]}
					style:top="{(m / Math.max(rows.length, 1)) * 100}%"
					aria-label={title(rows[m])}
					onclick={() => jump(m)}
				></button>
			{/each}
		</div>
	</div>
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
		grid-template-columns: minmax(0, 1fr) 12px;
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
	.mark {
		position: absolute;
		left: 0;
		right: 0;
		height: 4px;
		padding: 0;
		border: 0;
		border-radius: 0;
		background: var(--accent);
		cursor: pointer;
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
