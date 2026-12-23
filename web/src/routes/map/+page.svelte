<script lang="ts">
	import { hierarchy, treemap, treemapSquarify, type HierarchyRectangularNode } from 'd3-hierarchy';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { api, type Summary, type TreeNode, type TreeView } from '#lib/api.ts';
	import { bytes, percent } from '#lib/format.ts';
	import { t } from '#lib/i18n.svelte.ts';

	let summary = $state<Summary | null>(null);
	let view = $state<TreeView | null>(null);
	let error = $state<string | null>(null);
	let notFound = $state(false);
	let loading = $state(false);
	let width = $state(0);
	let height = $state(0);
	let hover = $state<{ node: TreeNode; x: number; y: number } | null>(null);

	const nodeParam = $derived(Number(page.url.searchParams.get('node')) || null);

	$effect(() => {
		api
			.summary()
			.then((s) => (summary = s))
			.catch((e: Error) => (error = e.message));
	});

	// Default to the first volume when no node is given.
	$effect(() => {
		if (!nodeParam && summary) {
			const first = summary.volumes.find((v) => v.root_entry);
			if (first) goto(`/map?node=${first.root_entry}`, { replaceState: true });
		}
	});

	$effect(() => {
		const node = nodeParam;
		if (!node) return;
		loading = true;
		api
			.tree(node, 2)
			.then((v) => {
				view = v;
				notFound = !v;
				error = null;
			})
			.catch((e: Error) => (error = e.message))
			.finally(() => (loading = false));
	});

	type Rect = HierarchyRectangularNode<TreeNode>;
	const HEADER = 20;

	type Tile = { rect: Rect; key: string; w: number; h: number; r: number };

	const tiles = $derived.by((): Tile[] => {
		if (!view || width < 10 || height < 10) return [];
		const root = hierarchy(view.root, (d) => d.children).sum((d) =>
			d.children.length ? 0 : d.bytes
		);
		root.sort((a, b) => (b.value ?? 0) - (a.value ?? 0));
		const laid = treemap<TreeNode>()
			.tile(treemapSquarify)
			.size([width, height])
			.paddingInner(2)
			.paddingOuter(2)
			.paddingTop((d) => (d.depth === 1 && d.children ? HEADER : 2))
			.round(true)(root);
		return laid
			.descendants()
			.filter((d) => d.depth > 0)
			.map((rect) => ({
				rect,
				key: String(rect.data.entry_id ?? `${rect.parent?.data.entry_id}:${rect.data.name}`),
				w: rect.x1 - rect.x0,
				h: rect.y1 - rect.y0,
				r: ratio(rect.data)
			}));
	});

	const volumeOfView = $derived(summary?.volumes.find((v) => v.id === view?.volume_id));

	function ratio(n: TreeNode) {
		return n.bytes ? n.dup_bytes / n.bytes : 0;
	}
	function fill(n: TreeNode) {
		// Square root: a folder 5 % duplicated must already stand out from 0 %.
		const r = ratio(n);
		const pct = r === 0 ? 0 : 14 + Math.sqrt(r) * 76;
		return `color-mix(in oklab, var(--dup) ${Math.round(pct)}%, var(--tile))`;
	}
	function open(n: TreeNode) {
		if (n.entry_id && n.entry_id !== view?.root.entry_id) goto(`/map?node=${n.entry_id}`);
	}
	function onVolume(e: Event) {
		const id = Number((e.target as HTMLSelectElement).value);
		const v = summary?.volumes.find((v) => v.id === id);
		if (v?.root_entry) goto(`/map?node=${v.root_entry}`);
	}
	function move(e: PointerEvent, node: TreeNode) {
		hover = { node, x: e.clientX, y: e.clientY };
	}
</script>

<svelte:head><title>{t('map.title')} · Gemello</title></svelte:head>

<div class="top">
	<div>
		<h1>{t('map.title')}</h1>
		<p class="sub">{t('map.intro')}</p>
	</div>
	{#if summary && summary.volumes.length > 1}
		<select value={view?.volume_id} onchange={onVolume} aria-label={t('map.volume')}>
			{#each summary.volumes as v (v.id)}
				<option value={v.id}
					>{v.remote ? `${v.node}:` : ''}{v.label ?? v.mount_hint ?? v.fs_uuid}</option
				>
			{/each}
		</select>
	{/if}
</div>

{#if error}
	<p class="error">{error}</p>
{:else if notFound}
	<p class="error">{t('map.not_found')}</p>
{/if}

{#if view}
	<div class="info">
		<nav class="crumbs mono" aria-label={t('map.path')}>
			{#each view.crumbs as c, i (c.entry_id)}
				{#if i > 0 && view.crumbs[i - 1].name !== '/'}<span class="sep">/</span>{/if}
				{#if i < view.crumbs.length - 1}
					<a href="/map?node={c.entry_id}">{c.name}</a>
				{:else}
					<strong>{c.name}</strong>
				{/if}
			{/each}
		</nav>
		<div class="stats num">
			<span>{bytes(view.root.bytes)}</span>
			<span>{t('common.files', { n: view.root.files })}</span>
			<span class="dup"
				>{t('map.dup_stats', {
					size: bytes(view.root.dup_bytes),
					pct: percent(view.root.dup_bytes, view.root.bytes)
				})}</span
			>
			{#if volumeOfView && !volumeOfView.online}<span class="badge">{t('card.offline')}</span>{/if}
		</div>
	</div>
{/if}

<div
	class={['map', { loading }]}
	bind:clientWidth={width}
	bind:clientHeight={height}
	onpointerleave={() => (hover = null)}
	role="presentation"
>
	{#each tiles as { rect, key, w, h, r } (key)}
		<button
			class={[
				'tile',
				`depth${rect.depth}`,
				{ clickable: rect.data.entry_id !== null, strong: r > 0.55 }
			]}
			style:left="{rect.x0}px"
			style:top="{rect.y0}px"
			style:width="{w}px"
			style:height="{h}px"
			style:background={fill(rect.data)}
			onclick={(e) => {
				e.stopPropagation();
				open(rect.data);
			}}
			onpointermove={(e) => {
				e.stopPropagation();
				move(e, rect.data);
			}}
			tabindex={rect.data.entry_id !== null && rect.depth === 1 ? 0 : -1}
			aria-label={t('map.tile_label', {
				name: rect.data.name,
				size: bytes(rect.data.bytes),
				pct: percent(rect.data.dup_bytes, rect.data.bytes)
			})}
		>
			{#if w > 44 && h > 16}
				<span class={['label', { muted: rect.data.entry_id === null }]}>{rect.data.name}</span>
			{/if}
			{#if rect.depth === 1 && w > 90 && h > 40}
				<span class="size num">{bytes(rect.data.bytes)}</span>
			{/if}
		</button>
	{/each}
	{#if view && tiles.length === 0 && !loading}
		<p class="empty">{t('map.no_files')}</p>
	{/if}
</div>

<div class="legend">
	<span class="num">{percent(0, 1)}</span>
	<span class="ramp"></span>
	<span class="num">{t('map.legend_max', { pct: percent(1, 1) })}</span>
</div>

{#if hover}
	<div class="tip" style:left="{hover.x + 14}px" style:top="{hover.y + 14}px">
		<strong>{hover.node.name}</strong>
		<span class="num">{bytes(hover.node.bytes)} · {t('common.files', { n: hover.node.files })}</span
		>
		<span class="num dup">
			{t('map.tip_dup', {
				size: bytes(hover.node.dup_bytes),
				pct: percent(hover.node.dup_bytes, hover.node.bytes)
			})}
		</span>
	</div>
{/if}

<style>
	.top {
		display: flex;
		justify-content: space-between;
		align-items: flex-start;
		gap: 16px;
	}
	.sub {
		margin-bottom: 16px;
	}
	.info {
		display: flex;
		flex-wrap: wrap;
		justify-content: space-between;
		gap: 8px 24px;
		margin-bottom: 10px;
	}
	.crumbs {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 2px;
		min-width: 0;
	}
	.sep {
		color: var(--muted);
	}
	.stats {
		display: flex;
		flex-wrap: wrap;
		gap: 16px;
		color: var(--muted);
	}
	.dup {
		color: var(--dup);
	}
	.map {
		position: relative;
		height: max(420px, calc(100vh - 290px));
		background: var(--surface);
		border: 1px solid var(--border);
		border-radius: var(--radius);
		overflow: hidden;
		transition: opacity 0.15s;
	}
	.map.loading {
		opacity: 0.55;
	}
	.tile {
		position: absolute;
		padding: 0;
		border: none;
		border-radius: 3px;
		overflow: hidden;
		text-align: start;
		cursor: default;
		color: var(--text);
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		transition: filter 0.1s;
	}
	.tile.depth1 {
		box-shadow: inset 0 0 0 1px rgb(0 0 0 / 8%);
	}
	.tile.depth2 {
		box-shadow: inset 0 0 0 1px rgb(0 0 0 / 5%);
	}
	.tile.clickable {
		cursor: pointer;
	}
	.tile.clickable:hover {
		filter: brightness(1.08);
	}
	.tile:focus-visible {
		outline: 2px solid var(--accent);
		outline-offset: -2px;
	}
	.tile.strong {
		color: #fff;
	}
	.label {
		display: block;
		max-width: 100%;
		padding: 2px 6px 0;
		font-size: 12px;
		line-height: 16px;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.depth1 > .label {
		font-weight: 600;
	}
	.label.muted {
		opacity: 0.7;
		font-style: italic;
	}
	.size {
		position: absolute;
		inset-inline-end: 6px;
		bottom: 4px;
		font-size: 11px;
		opacity: 0.75;
	}
	.legend {
		display: flex;
		align-items: center;
		gap: 8px;
		margin-top: 10px;
		color: var(--muted);
		font-size: 12px;
	}
	.ramp {
		width: 160px;
		height: 8px;
		border-radius: 4px;
		background: linear-gradient(
			to right,
			var(--tile),
			color-mix(in oklab, var(--dup) 14%, var(--tile)) 2%,
			color-mix(in oklab, var(--dup) 90%, var(--tile))
		);
	}
	/* The legend reads from the start edge: low share first. */
	:global([dir='rtl']) .ramp {
		transform: scaleX(-1);
	}
	.tip {
		position: fixed;
		z-index: 20;
		pointer-events: none;
		display: grid;
		gap: 2px;
		max-width: 320px;
		padding: 8px 10px;
		background: var(--surface);
		border: 1px solid var(--border);
		border-radius: 8px;
		box-shadow: 0 4px 16px rgb(0 0 0 / 15%);
		font-size: 12.5px;
	}
	.tip strong {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
</style>
