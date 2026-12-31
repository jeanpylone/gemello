<script lang="ts">
	import {
		api,
		type BackgroundView,
		type FileKind,
		type LibrarySummary,
		type Overview,
		type Volume,
		type Week
	} from '#lib/api.ts';
	import { ago, bytes, count, percent } from '#lib/format.ts';
	import { t, th, type Key } from '#lib/i18n.svelte.ts';
	import Advice from '#lib/components/Advice.svelte';
	import UsageChart from '#lib/components/UsageChart.svelte';

	let ov = $state<Overview | null>(null);
	let error = $state<string | null>(null);
	// The rest of the catalogue: library, fingerprints, what needs a look.
	let library = $state<LibrarySummary | null>(null);
	let prints = $state<BackgroundView | null>(null);
	let unsaved = $state<number | null>(null);
	let proposed = $state(0);
	let week = $state<Week | null>(null);
	$effect(() => {
		const load = () => {
			api
				.overview()
				.then((o) => {
					ov = o;
					error = null;
				})
				.catch((e: Error) => (error = e.message));
			api
				.library()
				.then((l) => (library = l))
				.catch(() => {});
			api
				.background()
				.then((b) => (prints = b))
				.catch(() => {});
			api
				.findCount(UNSAVED)
				.then((c) => (unsaved = c.items))
				.catch(() => {});
			api
				.weekly()
				.then((w) => (week = w.week))
				.catch(() => {});
			api
				.ops()
				.then((v) => (proposed = v.ops.filter((o) => o.status === 'proposed').length))
				.catch(() => {});
		};
		load();
		// Figures follow the analyses that the watched folders trigger.
		const timer = setInterval(load, 30_000);
		return () => clearInterval(timer);
	});
	const UNSAVED = 'type:image,video backup:no';

	// One colour per kind, from the most to the least "duplicated" hue.
	const KIND_COLOR: Record<FileKind, string> = {
		photos: 'var(--dup)',
		videos: '#e9a07c',
		archives: '#c98bd0',
		music: '#7fb3e6',
		documents: '#8fcf9d',
		other: 'var(--tile)'
	};
	const kinds = $derived((ov?.reclaim.by_kind ?? []).filter((k) => k.reclaimable > 0));

	const name = (v: Volume) => v.label ?? v.mount_hint ?? v.fs_uuid;
	const disks = $derived(
		[...(ov?.volumes ?? [])].sort(
			(a, b) => Number(a.remote) - Number(b.remote) || b.bytes - a.bytes
		)
	);
	const files = $derived((ov?.volumes ?? []).reduce((a, v) => a + v.files, 0));
	const machines = $derived(new Set((ov?.volumes ?? []).map((v) => v.node)).size);
	const offline = $derived((ov?.volumes ?? []).filter((v) => !v.online));

	// What needs a look, most serious first; nothing listed when all is well.
	type Item = { href: string; tone: 'bad' | 'unique' | 'acc' | 'off'; text: string; hint: string };
	const attention = $derived.by(() => {
		const out: Item[] = [];
		if (prints && prints.damaged > 0)
			out.push({
				href: '/integrity',
				tone: 'bad',
				text: t('home2.damaged', { n: prints.damaged }),
				hint: t('home2.damaged_hint')
			});
		if (unsaved)
			out.push({
				href: `/files?q=${encodeURIComponent(UNSAVED)}`,
				tone: 'unique',
				text: t('home2.unsaved', { n: unsaved }),
				hint: t('home2.unsaved_hint')
			});
		if (proposed)
			out.push({
				href: '/operations',
				tone: 'acc',
				text: t('home2.proposed', { n: proposed }),
				hint: t('home2.proposed_hint')
			});
		for (const v of offline)
			out.push({
				href: '/folders',
				tone: 'off',
				text: t('home2.offline', { name: name(v) }),
				hint: v.remote ? t('home.remote', { node: v.node }) : t('home2.offline_hint')
			});
		return out;
	});

	const signed = (n: number, text: (n: number) => string) =>
		(n > 0 ? '+' : n < 0 ? '−' : '') + text(Math.abs(n));
	/** One line; nothing when nothing moved. */
	const change = $derived.by(() => {
		const w = week;
		if (!w || !(w.files || w.bytes || w.dup_bytes || w.freed)) return null;
		const parts = [
			t('week.files', { count: signed(w.files, count), size: signed(w.bytes, bytes) }),
			t('week.dup', { size: signed(w.dup_bytes, bytes) })
		];
		if (w.freed) parts.push(t('week.freed', { size: bytes(w.freed) }));
		return parts;
	});

	const next: { href: string; title: Key; hint: Key }[] = [
		{ href: '/cleanup/folders', title: 'home.next_twins', hint: 'home.next_twins_hint' },
		{ href: '/cleanup/files', title: 'home.next_dupes', hint: 'home.next_dupes_hint' },
		{ href: '/cleanup/photos', title: 'home.next_similar', hint: 'home.next_similar_hint' }
	];
</script>

<svelte:head><title>{t('home.title')} · Gemello</title></svelte:head>

{#if error && !ov}
	<p class="error">{t('overview.unreachable', { error })}</p>
{:else if ov && ov.volumes.length === 0}
	<div class="card empty">
		<h2>{t('overview.empty_title')}</h2>
		<p>{@html th('overview.empty_body')}</p>
		<a class="cta" href="/folders">{t('overview.empty_cta')}</a>
	</div>
{:else if ov}
	<header class="intro">
		<h1>{t('home2.title')}</h1>
		<p class="meta num">
			{t('home2.where', { disks: ov.volumes.length, machines })} ·
			{ov.last_analysis
				? t('home.analysed', { when: ago(ov.last_analysis) })
				: t('home.never_analysed')}
		</p>
	</header>

	<section class="tiles">
		<a class="card tile" href="/files">
			<span class="label">{t('home2.files')}</span>
			<span class="big num">{count(files)}</span>
			<span class="hint num">{bytes(ov.bytes)}</span>
		</a>
		<a class="card tile" href="/library">
			<span class="label">{t('nav.library')}</span>
			{#if library}
				<span class="big num">{count(library.photos)}</span>
				<span class="hint num"
					>{t('home2.photos_etc', {
						photos: count(library.photos),
						tracks: count(library.tracks),
						videos: count(library.videos)
					})}</span
				>
			{:else}<span class="big num">…</span>{/if}
		</a>
		<a class="card tile" href="/integrity">
			<span class="label">{t('home2.prints')}</span>
			{#if prints}
				<span class="big num">{percent(prints.hashed, Math.max(1, prints.files))}</span>
				<span class="hint num"
					>{t('home2.prints_hint', {
						hashed: count(prints.hashed),
						checked: count(prints.checked)
					})}</span
				>
			{:else}<span class="big num">…</span>{/if}
		</a>
		<a class="card tile dup" href="/cleanup" title={t('home.reclaimable')}>
			<span class="label">{t('home2.duplicates')}</span>
			<span class="big num">{bytes(ov.reclaim.reclaimable)}</span>
			<span class="hint num">{t('home.groups', { n: ov.reclaim.groups })}</span>
		</a>
	</section>

	{#if change}
		<p class="card week num">
			<b>{t('week.title')}</b>
			{#each change as c (c)}<span>{c}</span>{/each}
		</p>
	{/if}

	<section>
		<h2>{t('home2.attention')}</h2>
		{#if attention.length}
			<ul class="card attention">
				{#each attention as a (a.text)}
					<li>
						<a href={a.href} class={['att', a.tone]}>
							<span class="dot" aria-hidden="true"></span>
							<span class="what"><b>{a.text}</b><small>{a.hint}</small></span>
							<span class="go" aria-hidden="true">›</span>
						</a>
					</li>
				{/each}
			</ul>
		{:else}
			<p class="card allgood">✓ {t('home2.all_good')}</p>
		{/if}
	</section>

	<section>
		<h2>{t('home2.duplicates')}</h2>
		<div class="card dups">
			<div class="stack" role="img" aria-label={t('home.by_kind')}>
				{#each kinds as k (k.key)}
					<i
						style:width="{(100 * k.reclaimable) / Math.max(1, ov.reclaim.reclaimable)}%"
						style:background={KIND_COLOR[k.key]}
						title="{t(`home.kind.${k.key}`)} · {bytes(k.reclaimable)}"
					></i>
				{/each}
			</div>
			<ul class="legend">
				{#each kinds as k (k.key)}
					<li>
						<i style:background={KIND_COLOR[k.key]}></i>{t(`home.kind.${k.key}`)}
						<b class="num">{bytes(k.reclaimable)}</b>
					</li>
				{/each}
			</ul>
			<p class="explain">{t('home.explain', { dup: bytes(ov.reclaim.duplicated) })}</p>
			{#if ov.reclaim.expected > 0}
				<p class="explain">
					{t('home.expected', { size: bytes(ov.reclaim.expected) })}
					<a href="/rules">{t('nav.rules')}</a>
				</p>
			{/if}
			<div class="next">
				{#each next as n (n.href)}
					<a class="step" href={n.href}>
						<b>{t(n.title)}</b><span>{t(n.hint)}</span>
					</a>
				{/each}
			</div>
		</div>
		<Advice />
	</section>

	<section>
		<h2>{t('home.disks')}</h2>
		<div class="card disks">
			{#each disks as v (v.id)}
				<a class={['disk', !v.online && 'off']} href="/files">
					<span class="dname">
						<b>{name(v)}</b>
						<small>
							{#if v.remote}{t('home.remote', { node: v.node })} ·
							{/if}{#if !v.online}{t('home.offline')} ·
							{/if}{t('home.files', { n: v.files })}
						</small>
					</span>
					<span class="dbar" title={percent(v.dup_bytes, v.bytes)}>
						<i style:width="{(100 * v.dup_bytes) / Math.max(1, v.bytes)}%"></i>
					</span>
					<span class="dnum num">
						<b>{bytes(v.bytes)}</b>
						<small class="dup">{t('home.disk_dup', { size: bytes(v.dup_bytes) })}</small>
					</span>
				</a>
			{/each}
		</div>
	</section>

	<UsageChart volumes={ov.volumes} />
{:else}
	<p class="sub">{t('home.computing')}</p>
{/if}

<style>
	section {
		margin-bottom: 28px;
	}
	h2 {
		font-size: 15px;
		margin: 0 0 10px;
	}
	.label {
		color: var(--muted);
		font-size: 13.5px;
	}
	.intro {
		margin-bottom: 16px;
	}
	h1 {
		margin: 0;
		font-size: 22px;
	}
	.week {
		display: flex;
		flex-wrap: wrap;
		gap: 4px 18px;
		margin: -12px 0 28px;
		padding: 10px 16px;
		font-size: 13.5px;
	}
	.week span {
		color: var(--muted);
	}
	.tiles {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(min(100%, 200px), 1fr));
		gap: 12px;
	}
	.tile {
		display: flex;
		flex-direction: column;
		gap: 2px;
		color: var(--text);
	}
	.tile:hover {
		border-color: var(--accent);
	}
	.tile .hint {
		font-size: 12.5px;
		color: var(--muted);
	}
	.tile.dup .big {
		color: var(--dup);
	}
	.big {
		font-size: 30px;
		font-weight: 700;
		line-height: 1.15;
		letter-spacing: -0.01em;
	}
	.attention {
		list-style: none;
		margin: 0;
		padding: 4px 0;
	}
	.attention li + li {
		border-top: 1px solid var(--border);
	}
	.att {
		display: flex;
		align-items: center;
		gap: 12px;
		padding: 10px 16px;
		color: var(--text);
	}
	.att:hover {
		background: var(--surface-2);
	}
	.att .dot {
		width: 10px;
		height: 10px;
		border-radius: 50%;
		flex: none;
	}
	.att.bad .dot {
		background: var(--bad);
	}
	.att.unique .dot {
		background: var(--unique);
	}
	.att.acc .dot {
		background: var(--accent);
	}
	.att.off .dot {
		background: var(--muted);
	}
	.att .what {
		flex: 1;
		display: flex;
		flex-direction: column;
		min-width: 0;
	}
	.att small {
		color: var(--muted);
		font-size: 12.5px;
	}
	.att .go {
		color: var(--muted);
		font-size: 18px;
	}
	.allgood {
		margin: 0;
		color: var(--ok);
		font-weight: 600;
	}
	.dups {
		margin-bottom: 12px;
	}
	.stack {
		display: flex;
		height: 14px;
		border-radius: 5px;
		overflow: hidden;
		background: var(--surface-2);
	}
	.stack i {
		display: block;
		min-width: 2px;
	}
	.legend {
		list-style: none;
		padding: 0;
		margin: 10px 0 0;
		display: flex;
		flex-wrap: wrap;
		gap: 4px 16px;
		font-size: 13px;
		color: var(--muted);
	}
	.legend i {
		display: inline-block;
		width: 9px;
		height: 9px;
		border-radius: 2px;
		margin-inline-end: 6px;
	}
	.legend b {
		color: var(--text);
		font-weight: 600;
		margin-inline-start: 4px;
	}
	.explain {
		font-size: 13px;
		color: var(--muted);
		margin: 14px 0 0;
		max-width: 62ch;
	}
	.meta {
		font-size: 12.5px;
		color: var(--muted);
		margin: 8px 0 0;
	}
	.dbar {
		height: 8px;
		border-radius: 4px;
		background: var(--surface-2);
		overflow: hidden;
	}
	.dbar i {
		display: block;
		height: 100%;
		background: var(--dup);
	}
	.next {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(min(100%, 200px), 1fr));
		gap: 8px;
		margin-top: 14px;
	}
	.step {
		display: flex;
		flex-direction: column;
		gap: 4px;
		color: var(--text);
		text-align: start;
		font: inherit;
		cursor: pointer;
	}
	.step span {
		color: var(--muted);
		font-size: 13px;
	}
	.step {
		padding: 10px 12px;
		border-radius: 8px;
		background: var(--surface-2);
	}
	.step:hover {
		background: var(--accent-soft);
	}
	.disks {
		padding-block: 4px;
	}
	.disk {
		display: grid;
		grid-template-columns: minmax(0, 1.3fr) minmax(0, 1fr) minmax(0, 15em);
		gap: 14px;
		align-items: center;
		padding: 10px 0;
		border-top: 1px solid var(--border);
		color: var(--text);
	}
	.disk:first-child {
		border-top: 0;
	}
	.disk.off {
		opacity: 0.6;
	}
	.dname,
	.dnum {
		display: flex;
		flex-direction: column;
	}
	.dnum {
		text-align: end;
	}
	.dname small,
	.dnum small {
		font-size: 12px;
		color: var(--muted);
	}
	.dnum small.dup {
		color: var(--dup);
	}
	@media (max-width: 640px) {
		.disk {
			grid-template-columns: minmax(0, 1fr) auto;
		}
		.dbar {
			grid-column: 1 / 3;
			grid-row: 2;
		}
	}
	.empty {
		text-align: center;
		padding: 40px;
	}
	.cta {
		display: inline-block;
		margin-top: 8px;
		padding: 8px 16px;
		border-radius: 8px;
		background: var(--accent);
		color: #fff;
		font-weight: 600;
	}
</style>
