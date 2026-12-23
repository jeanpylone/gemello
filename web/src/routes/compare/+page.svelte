<script lang="ts">
	import { page } from '$app/state';
	import { api, type CompareStatus, type Comparison } from '#lib/api.ts';
	import { bytes, count, percent } from '#lib/format.ts';
	import { t, th } from '#lib/i18n.svelte.ts';
	import PathLabel from '#lib/components/PathLabel.svelte';

	const a = $derived(Number(page.url.searchParams.get('a')));
	const b = $derived(Number(page.url.searchParams.get('b')));

	let cmp = $state<Comparison | null>(null);
	let error = $state<string | null>(null);
	let filter = $state<CompareStatus | 'all' | 'diff'>('diff');

	$effect(() => {
		cmp = null;
		api
			.compare(a, b)
			.then((c) => {
				cmp = c;
				if (c && c.counts.only_a + c.counts.changed + c.counts.only_b === 0) filter = 'all';
			})
			.catch((e: Error) => (error = e.message));
	});

	const label = (s: CompareStatus) => t(`compare.status.${s}`);
	const rows = $derived(
		cmp?.rows.filter((r) =>
			filter === 'all'
				? true
				: filter === 'diff'
					? r.status === 'only_a' || r.status === 'only_b' || r.status === 'changed'
					: r.status === filter
		) ?? []
	);
	function swap() {
		location.search = `?a=${b}&b=${a}`;
	}
</script>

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
		<div class="chips">
			<button class={['chip', { on: filter === 'diff' }]} onclick={() => (filter = 'diff')}
				>{t('compare.filter.diff')}
				<b>{count(cmp.counts.only_a + cmp.counts.changed + cmp.counts.only_b)}</b></button
			>
			<button class={['chip same', { on: filter === 'same' }]} onclick={() => (filter = 'same')}
				>{t('compare.filter.same')} <b>{count(cmp.counts.same)}</b></button
			>
			<button class={['chip moved', { on: filter === 'moved' }]} onclick={() => (filter = 'moved')}
				>{t('compare.filter.moved')} <b>{count(cmp.counts.moved)}</b></button
			>
			<button
				class={['chip changed', { on: filter === 'changed' }]}
				onclick={() => (filter = 'changed')}
				>{t('compare.filter.changed')} <b>{count(cmp.counts.changed)}</b></button
			>
			<button class={['chip only', { on: filter === 'only_a' }]} onclick={() => (filter = 'only_a')}
				>{t('compare.filter.only_a')} <b>{count(cmp.counts.only_a)}</b></button
			>
			<button class={['chip', { on: filter === 'only_b' }]} onclick={() => (filter = 'only_b')}
				>{t('compare.filter.only_b')} <b>{count(cmp.counts.only_b)}</b></button
			>
			<button class={['chip', { on: filter === 'all' }]} onclick={() => (filter = 'all')}
				>{t('compare.filter.all')}</button
			>
		</div>
	</div>

	<div class="card table">
		{#each rows as r, i (i)}
			<div class={['line', r.status]}>
				<span class="mono cell">{r.a ?? ''}</span>
				<span class="st">{label(r.status)}</span>
				<span class="mono cell">{r.b ?? ''}</span>
				<span class="num size">{bytes(r.size)}</span>
			</div>
		{:else}
			<p class="empty">{t('compare.nothing')}</p>
		{/each}
		{#if cmp.truncated}<p class="hint pad">{t('compare.truncated')}</p>{/if}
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
	.chips {
		display: flex;
		flex-wrap: wrap;
		gap: 6px;
		margin-top: 12px;
	}
	.chip {
		border-radius: 99px;
		padding: 4px 12px;
		font-size: 13px;
	}
	.chip.on {
		border-color: var(--accent);
		background: var(--accent-soft);
		color: var(--accent);
	}
	.table {
		padding: 6px 0;
	}
	.line {
		display: grid;
		grid-template-columns: minmax(0, 1fr) 130px minmax(0, 1fr) 80px;
		gap: 12px;
		padding: 5px 16px;
		align-items: center;
		border-bottom: 1px solid var(--border);
	}
	.line:last-child {
		border-bottom: none;
	}
	.cell {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.st {
		font-size: 11.5px;
		font-weight: 600;
		text-align: center;
		border-radius: 99px;
		padding: 1px 6px;
		background: var(--surface-2);
		color: var(--muted);
	}
	.line.same .st {
		color: var(--ok);
	}
	.line.moved .st {
		color: var(--ok);
	}
	.line.changed .st {
		color: var(--accent);
		background: var(--accent-soft);
	}
	.line.only_a .st,
	.line.only_b .st {
		color: var(--dup);
		background: var(--dup-soft);
	}
	.size {
		text-align: end;
		color: var(--muted);
		font-size: 12.5px;
	}
	.pad {
		padding: 8px 16px;
		margin: 0;
	}
	@media (max-width: 760px) {
		.sides {
			grid-template-columns: 1fr;
		}
		.line {
			grid-template-columns: 1fr;
			gap: 2px;
		}
		.st {
			justify-self: start;
		}
	}
</style>
