<script lang="ts">
	import { api, type DupGroup, type Page, type Summary, type TwinGroup } from '#lib/api.ts';
	import { ago, bytes, count, percent } from '#lib/format.ts';
	import TwinCard from '#lib/components/TwinCard.svelte';
	import DupCard from '#lib/components/DupCard.svelte';
	import { goto } from '$app/navigation';
	import { t, th } from '#lib/i18n.svelte.ts';

	let building = $state(false);
	/** One click: a reviewable plan with sensible defaults. */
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

	let summary = $state<Summary | null>(null);
	let twins = $state<Page<TwinGroup> | null>(null);
	let dupes = $state<Page<DupGroup> | null>(null);
	let error = $state<string | null>(null);
	let empties = $state(0);

	$effect(() => {
		Promise.all([
			api.summary(),
			api.twins({ limit: 3 }),
			api.dupes({ limit: 3, min_size: 1 << 20 })
		])
			.then(([s, t, d]) => {
				summary = s;
				twins = t;
				dupes = d;
			})
			.catch((e: Error) => (error = e.message));
		api
			.emptyDirs()
			.then((e) => (empties = e.total))
			.catch(() => {});
	});
</script>

<svelte:head><title>{t('overview.title')} · Gemello</title></svelte:head>

<h1>{t('overview.title')}</h1>
<p class="sub">
	{#if summary}{t('overview.last_analysis', { when: ago(summary.last_analysis) })}{:else}&nbsp;{/if}
</p>

{#if error}
	<p class="error">{t('overview.unreachable', { error })}</p>
{:else if summary && summary.volumes.length === 0}
	<div class="card empty">
		<h2>{t('overview.empty_title')}</h2>
		<p>{@html th('overview.empty_body')}</p>
		<a class="cta" href="/folders">{t('overview.empty_cta')}</a>
	</div>
{:else if summary && twins && dupes}
	<section class="tiles">
		<div class="card tile">
			<span class="label">{t('overview.indexed')}</span>
			<span class="value num">{bytes(summary.bytes)}</span>
			<span class="hint num"
				>{t('overview.indexed_hint', {
					n: summary.volumes.length,
					files: count(summary.files)
				})}</span
			>
		</div>
		<div class="card tile">
			<span class="label">{t('overview.tile_twins')}</span>
			<span class="value num dup">{bytes(twins.reclaimable)}</span>
			<span class="hint num">{t('overview.twins_hint', { n: twins.total })}</span>
		</div>
		<div class="card tile">
			<span class="label">{t('overview.tile_dupes')}</span>
			<span class="value num dup">{bytes(summary.dup_reclaimable)}</span>
			<span class="hint num">
				{t('overview.dupes_hint', {
					n: summary.dup_groups,
					pct: percent(summary.dup_reclaimable, summary.bytes)
				})}
			</span>
		</div>
	</section>

	{#if summary.dup_reclaimable > 0 || (twins && twins.total > 0)}
		<div class="card cta">
			<div>
				<strong>{t('overview.cta_title')}</strong>
				<span class="hint">{t('overview.cta_text')}</span>
			</div>
			<button class="primary" disabled={building} onclick={cleanUp}
				>{building ? t('overview.building') : t('overview.clean_up')}</button
			>
		</div>
	{/if}

	{#if empties > 0}
		<p class="quick">
			<a href="/twins?tab=included">{t('overview.included_link')}</a>
			<a href="/empty">{t('overview.empty_link', { n: empties })}</a>
		</p>
	{/if}

	<section>
		<h2>{t('overview.volumes')}</h2>
		<div class="card table-wrap">
			<table>
				<thead>
					<tr>
						<th>{t('overview.col_volume')}</th>
						<th>{t('overview.col_status')}</th>
						<th class="r">{t('overview.col_files')}</th>
						<th class="r">{t('overview.col_size')}</th>
						<th>{t('overview.col_identity')}</th>
					</tr>
				</thead>
				<tbody>
					{#each summary.volumes as v (v.id)}
						<tr>
							<td>
								<a href={v.root_entry ? `/map?node=${v.root_entry}` : '/map'}>
									{v.remote ? `${v.node}:` : ''}{v.label ?? v.mount_hint ?? v.fs_uuid}
								</a>
								{#if v.removable}<span class="badge">{t('overview.removable')}</span>{/if}
							</td>
							<td>
								<span class={['badge', { ok: v.online }]}
									>{v.remote
										? t('overview.on_node', { node: v.node })
										: v.online
											? t('overview.online')
											: t('card.offline')}</span
								>
							</td>
							<td class="r num">{count(v.files)}</td>
							<td class="r num">{bytes(v.bytes)}</td>
							<td class="mono id" title={v.fs_uuid}>{v.fs_uuid}</td>
						</tr>
					{/each}
				</tbody>
			</table>
		</div>
	</section>

	<section class="cols">
		<div>
			<div class="h">
				<h2>{t('overview.largest_twins')}</h2>
				<a href="/twins">{t('overview.see_all')}</a>
			</div>
			<div class="list">
				{#each twins.items as g, i (i)}<TwinCard group={g} />{:else}<p class="card empty">
						{t('overview.no_twins')}
					</p>{/each}
			</div>
		</div>
		<div>
			<div class="h">
				<h2>{t('overview.largest_dupes')}</h2>
				<a href="/dupes">{t('overview.see_all')}</a>
			</div>
			<div class="list">
				{#each dupes.items as g (g.hash)}<DupCard group={g} />{:else}<p class="card empty">
						{t('overview.no_dupes')}
					</p>{/each}
			</div>
		</div>
	</section>
{:else}
	<p class="sub">{t('common.loading')}</p>
{/if}

<style>
	.cta {
		display: inline-block;
		margin-top: 8px;
		padding: 8px 18px;
		border-radius: 8px;
		background: var(--accent);
		color: #fff;
		font-weight: 600;
	}
	section {
		margin-bottom: 28px;
	}
	.cta {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 16px;
		margin-bottom: 24px;
		border-color: var(--accent);
		background: var(--accent-soft);
	}
	.cta > div {
		display: grid;
		gap: 2px;
	}
	.cta .primary {
		background: var(--accent);
		border-color: var(--accent);
		color: #fff;
		font-weight: 600;
		flex: none;
	}
	.quick {
		display: flex;
		gap: 20px;
		flex-wrap: wrap;
		margin: -12px 0 24px;
		font-size: 13.5px;
	}
	.tiles {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(220px, 1fr));
		gap: 16px;
	}
	.tile {
		display: flex;
		flex-direction: column;
		gap: 2px;
	}
	.label {
		color: var(--muted);
		font-size: 13px;
	}
	.value {
		font-size: 28px;
		font-weight: 700;
		letter-spacing: -0.02em;
	}
	.value.dup {
		color: var(--dup);
	}
	.hint {
		color: var(--muted);
		font-size: 12.5px;
	}
	.table-wrap {
		padding: 0;
		overflow-x: auto;
	}
	table {
		width: 100%;
		border-collapse: collapse;
	}
	th,
	td {
		text-align: start;
		padding: 10px 16px;
		border-bottom: 1px solid var(--border);
		white-space: nowrap;
	}
	th {
		font-size: 12px;
		font-weight: 600;
		color: var(--muted);
	}
	tr:last-child td {
		border-bottom: none;
	}
	.r {
		text-align: end;
	}
	.id {
		color: var(--muted);
		max-width: 280px;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	td .badge {
		margin-inline-start: 6px;
	}
	.cols {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(min(380px, 100%), 1fr));
		gap: 24px;
	}
	.h {
		display: flex;
		justify-content: space-between;
		align-items: baseline;
	}
	.list {
		display: grid;
		gap: 12px;
	}
	@media (max-width: 640px) {
		.cols {
			grid-template-columns: 1fr;
		}
	}
</style>
