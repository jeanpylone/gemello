<script lang="ts">
	import { api, type DupGroup, type Page, type Summary, type TwinGroup } from '#lib/api.ts';
	import { ago, bytes, count, percent } from '#lib/format.ts';
	import TwinCard from '#lib/components/TwinCard.svelte';
	import DupCard from '#lib/components/DupCard.svelte';
	import { goto } from '$app/navigation';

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

<svelte:head><title>Overview · Gemello</title></svelte:head>

<h1>Overview</h1>
<p class="sub">
	{#if summary}Last analysis {ago(summary.last_analysis)}{:else}&nbsp;{/if}
</p>

{#if error}
	<p class="error">Hub unreachable: {error}</p>
{:else if summary && summary.volumes.length === 0}
	<div class="card empty">
		<h2>Nothing indexed yet</h2>
		<p>Run <code class="mono">gemello scan /path/to/folder</code>, then reload this page.</p>
	</div>
{:else if summary && twins && dupes}
	<section class="tiles">
		<div class="card tile">
			<span class="label">Indexed</span>
			<span class="value num">{bytes(summary.bytes)}</span>
			<span class="hint num"
				>{count(summary.files)} files on {summary.volumes.length}
				{summary.volumes.length === 1 ? 'volume' : 'volumes'}</span
			>
		</div>
		<div class="card tile">
			<span class="label">Twin folders</span>
			<span class="value num dup">{bytes(twins.reclaimable)}</span>
			<span class="hint num">{count(twins.total)} groups of folders ≥ 1 MiB</span>
		</div>
		<div class="card tile">
			<span class="label">Duplicate files</span>
			<span class="value num dup">{bytes(summary.dup_reclaimable)}</span>
			<span class="hint num">
				{count(summary.dup_groups)} groups · {percent(summary.dup_reclaimable, summary.bytes)} of indexed
			</span>
		</div>
	</section>

	{#if summary.dup_reclaimable > 0 || (twins && twins.total > 0)}
		<div class="card cta">
			<div>
				<strong>Ready to reclaim space?</strong>
				<span class="hint"
					>Build a plan from twin folders, included folders and duplicate files over 1 MiB. You
					review every group; nothing moves until you apply it, and it can be undone.</span
				>
			</div>
			<button class="primary" disabled={building} onclick={cleanUp}
				>{building ? 'Building…' : 'Clean up'}</button
			>
		</div>
	{/if}

	{#if empties > 0}
		<p class="quick">
			<a href="/twins?tab=included">Folders included in others →</a>
			<a href="/empty">{empties} empty folders →</a>
		</p>
	{/if}

	<section>
		<h2>Volumes</h2>
		<div class="card table-wrap">
			<table>
				<thead>
					<tr
						><th>Volume</th><th>Status</th><th class="r">Files</th><th class="r">Size</th><th
							>Identity</th
						></tr
					>
				</thead>
				<tbody>
					{#each summary.volumes as v (v.id)}
						<tr>
							<td>
								<a href={v.root_entry ? `/map?node=${v.root_entry}` : '/map'}>
									{v.remote ? `${v.node}:` : ''}{v.label ?? v.mount_hint ?? v.fs_uuid}
								</a>
								{#if v.removable}<span class="badge">removable</span>{/if}
							</td>
							<td>
								<span class={['badge', { ok: v.online }]}
									>{v.remote ? `on ${v.node}` : v.online ? 'online' : 'offline'}</span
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
				<h2>Largest twin folders</h2>
				<a href="/twins">See all →</a>
			</div>
			<div class="list">
				{#each twins.items as g, i (i)}<TwinCard group={g} />{:else}<p class="card empty">
						No twin folders.
					</p>{/each}
			</div>
		</div>
		<div>
			<div class="h">
				<h2>Largest duplicate files</h2>
				<a href="/dupes">See all →</a>
			</div>
			<div class="list">
				{#each dupes.items as g (g.hash)}<DupCard group={g} />{:else}<p class="card empty">
						No duplicate files.
					</p>{/each}
			</div>
		</div>
	</section>
{:else}
	<p class="sub">Loading…</p>
{/if}

<style>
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
		text-align: left;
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
		text-align: right;
	}
	.id {
		color: var(--muted);
		max-width: 280px;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	td .badge {
		margin-left: 6px;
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
