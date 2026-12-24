<script lang="ts">
	import { goto } from '$app/navigation';
	import { api, type FileKind, type Overview, type Volume } from '#lib/api.ts';
	import { ago, bytes, percent } from '#lib/format.ts';
	import { t, th, type Key } from '#lib/i18n.svelte.ts';

	let ov = $state<Overview | null>(null);
	let error = $state<string | null>(null);
	$effect(() => {
		const load = () =>
			api
				.overview()
				.then((o) => {
					ov = o;
					error = null;
				})
				.catch((e: Error) => (error = e.message));
		load();
		// Figures follow the analyses that the watched folders trigger.
		const timer = setInterval(load, 30_000);
		return () => clearInterval(timer);
	});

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
	const sizes = $derived(ov?.reclaim.by_size ?? []);
	const maxSize = $derived(Math.max(1, ...sizes.map((s) => s.reclaimable)));

	function sizeLabel(i: number): string {
		const s = sizes[i];
		return s.key > 0
			? t('home.size_at_least', { size: bytes(s.key) })
			: t('home.size_below', { size: bytes(sizes[i - 1]?.key ?? 0) });
	}

	const name = (v: Volume) => v.label ?? v.mount_hint ?? v.fs_uuid;
	const disks = $derived(
		[...(ov?.volumes ?? [])].sort(
			(a, b) => Number(a.remote) - Number(b.remote) || b.bytes - a.bytes
		)
	);

	let building = $state(false);
	/** A reviewable plan with sensible defaults (the cart replaces it later). */
	async function cleanUp() {
		building = true;
		try {
			const { id } = await api.createPlan({
				action: 'quarantine',
				twins_min_size: 1 << 20,
				included_min_size: 1 << 20,
				dupes_min_size: 1 << 20,
				rules: { prefer: [], avoid: [], avoid_copy_names: true, tie: 'oldest' }
			});
			goto(`/plans/${id}`);
		} catch (e) {
			error = (e as Error).message;
			building = false;
		}
	}

	const next: { href: string; title: Key; hint: Key }[] = [
		{ href: '/twins', title: 'home.next_twins', hint: 'home.next_twins_hint' },
		{ href: '/dupes', title: 'home.next_dupes', hint: 'home.next_dupes_hint' },
		{ href: '/similar', title: 'home.next_similar', hint: 'home.next_similar_hint' }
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
	<section class="hero">
		<div class="card main">
			<span class="label">{t('home.reclaimable')}</span>
			<span class="big num">{bytes(ov.reclaim.reclaimable)}</span>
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
			<p class="meta num">
				{t('home.groups', { n: ov.reclaim.groups })} ·
				{t('home.indexed', { bytes: bytes(ov.bytes), n: ov.volumes.length })} ·
				{ov.last_analysis
					? t('home.analysed', { when: ago(ov.last_analysis) })
					: t('home.never_analysed')}
			</p>
		</div>
		<div class="card sizes">
			<h2>{t('home.by_size')}</h2>
			{#each sizes as s, i (s.key)}
				<div class="srow">
					<span>{sizeLabel(i)}</span>
					<span class="bar"><i style:width="{(100 * s.reclaimable) / maxSize}%"></i></span>
					<b class="num">{bytes(s.reclaimable)}</b>
					<small class="num">{t('home.files', { n: s.groups })}</small>
				</div>
			{/each}
		</div>
	</section>

	<section>
		<h2>{t('home.next')}</h2>
		<div class="next">
			{#each next as n (n.href)}
				<a class="card step" href={n.href}>
					<b>{t(n.title)}</b><span>{t(n.hint)}</span>
				</a>
			{/each}
			<button class="card step go" disabled={building} onclick={cleanUp}>
				<b>{building ? t('overview.building') : t('home.next_clean')}</b>
				<span>{t('home.next_clean_hint')}</span>
			</button>
		</div>
		<p class="soon">{t('home.soon')}</p>
	</section>

	<section>
		<h2>{t('home.disks')}</h2>
		<div class="card disks">
			{#each disks as v (v.id)}
				<a class={['disk', !v.online && 'off']} href="/tree">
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
	.hero {
		display: grid;
		grid-template-columns: minmax(0, 1.4fr) minmax(0, 1fr);
		gap: 16px;
	}
	@media (max-width: 860px) {
		.hero {
			grid-template-columns: 1fr;
		}
	}
	.main {
		display: flex;
		flex-direction: column;
	}
	.label {
		color: var(--muted);
		font-size: 13.5px;
	}
	.big {
		font-size: 52px;
		font-weight: 800;
		line-height: 1.05;
		letter-spacing: -0.02em;
		margin: 4px 0 12px;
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
	.sizes h2 {
		margin-bottom: 6px;
	}
	.srow {
		display: grid;
		grid-template-columns: minmax(0, 9.5em) minmax(0, 1fr) auto;
		gap: 2px 10px;
		align-items: center;
		padding: 8px 0;
		border-top: 1px solid var(--border);
		font-size: 13px;
	}
	.srow small {
		grid-column: 2 / 4;
		color: var(--muted);
		font-size: 12px;
	}
	.bar,
	.dbar {
		height: 8px;
		border-radius: 4px;
		background: var(--surface-2);
		overflow: hidden;
	}
	.bar i,
	.dbar i {
		display: block;
		height: 100%;
		background: var(--dup);
	}
	.next {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(min(100%, 220px), 1fr));
		gap: 12px;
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
	.step:hover {
		border-color: var(--accent);
	}
	.go b {
		color: var(--accent);
	}
	.soon {
		font-size: 12.5px;
		color: var(--muted);
		margin: 10px 0 0;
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
