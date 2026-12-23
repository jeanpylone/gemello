<script lang="ts">
	import { goto } from '$app/navigation';
	import { api, type PlanOptions, type PlanSummary } from '#lib/api.ts';
	import { ago, bytes, count } from '#lib/format.ts';

	const SIZES = [
		{ label: 'any size', value: 1 },
		{ label: '≥ 1 MiB', value: 1 << 20 },
		{ label: '≥ 10 MiB', value: 10 << 20 },
		{ label: '≥ 100 MiB', value: 100 << 20 },
		{ label: '≥ 1 GiB', value: 1 << 30 }
	];

	let plans = $state<PlanSummary[] | null>(null);
	let error = $state<string | null>(null);
	let building = $state(false);

	let action = $state<'quarantine' | 'hardlink'>('quarantine');
	let withTwins = $state(true);
	let twinsMin = $state(1 << 20);
	let withIncluded = $state(true);
	let withDupes = $state(true);
	let dupesMin = $state(1 << 20);
	let prefer = $state('');
	let avoid = $state('');
	let tie = $state<'oldest' | 'newest' | 'shortest'>('oldest');
	let avoidCopyNames = $state(true);

	$effect(() => {
		api
			.plans()
			.then((p) => (plans = p))
			.catch((e: Error) => (error = e.message));
	});

	const lines = (s: string) =>
		s
			.split('\n')
			.map((l) => l.trim())
			.filter(Boolean);

	async function build(e: SubmitEvent) {
		e.preventDefault();
		building = true;
		error = null;
		const opts: PlanOptions = {
			action,
			twins_min_size: action === 'quarantine' && withTwins ? twinsMin : null,
			dupes_min_size: withDupes ? dupesMin : null,
			included_min_size: action === 'quarantine' && withIncluded ? twinsMin : null,
			rules: { prefer: lines(prefer), avoid: lines(avoid), avoid_copy_names: avoidCopyNames, tie }
		};
		try {
			const { id } = await api.createPlan(opts);
			goto(`/plans/${id}`);
		} catch (err) {
			error = (err as Error).message;
			building = false;
		}
	}

	const STATUS: Record<string, string> = {
		draft: 'draft',
		executing: 'running…',
		done: 'applied',
		partial: 'partly applied',
		undoing: 'undoing…',
		undone: 'undone',
		'undo-partial': 'partly undone',
		purged: 'purged'
	};
</script>

<svelte:head><title>Plans · Gemello</title></svelte:head>

<h1>Plans</h1>
<p class="sub">
	A plan picks one copy to keep in each group and decides what to do with the others. Nothing
	happens until you apply it, and a quarantine can be undone until it is purged.
</p>

<form class="card" onsubmit={build}>
	<h2>New plan</h2>
	<div class="grid">
		<fieldset>
			<legend>Action</legend>
			<label class="choice">
				<input type="radio" bind:group={action} value="quarantine" />
				<span
					><strong>Quarantine</strong><small
						>Move copies to <code class="mono">.gemello-quarantine</code> on the same volume. Reversible;
						space is freed when you purge.</small
					></span
				>
			</label>
			<label class="choice">
				<input type="radio" bind:group={action} value="hardlink" />
				<span
					><strong>Hard links</strong><small
						>Replace duplicate files by links to the kept copy (same volume only). Frees space at
						once; every path keeps working.</small
					></span
				>
			</label>
		</fieldset>

		<fieldset>
			<legend>Include</legend>
			<label class={['row', { disabled: action === 'hardlink' }]}>
				<input type="checkbox" bind:checked={withTwins} disabled={action === 'hardlink'} />
				Twin folders
				<select bind:value={twinsMin} disabled={!withTwins || action === 'hardlink'}>
					{#each SIZES as s (s.value)}<option value={s.value}>{s.label}</option>{/each}
				</select>
			</label>
			<label class={['row', { disabled: action === 'hardlink' }]}>
				<input type="checkbox" bind:checked={withIncluded} disabled={action === 'hardlink'} />
				Folders contained in a bigger one (same size limit)
			</label>
			<label class="row">
				<input type="checkbox" bind:checked={withDupes} />
				Duplicate files
				<select bind:value={dupesMin} disabled={!withDupes}>
					{#each SIZES as s (s.value)}<option value={s.value}>{s.label}</option>{/each}
				</select>
			</label>
			<p class="hint">Twin folders are handled first; files inside them are not counted twice.</p>
		</fieldset>

		<fieldset class="wide">
			<legend>Which copy to keep</legend>
			<div class="two">
				<label class="stack">
					Prefer copies under (one path per line, in order)
					<textarea bind:value={prefer} rows="3" placeholder="/share/Photos"></textarea>
				</label>
				<label class="stack">
					Remove copies under first
					<textarea bind:value={avoid} rows="3" placeholder="/share/Backup&#10;/home/me/Downloads"
					></textarea>
				</label>
			</div>
			<div class="two">
				<label class="row">
					Otherwise keep the
					<select bind:value={tie}>
						<option value="oldest">oldest copy</option>
						<option value="newest">newest copy</option>
						<option value="shortest">shortest path</option>
					</select>
				</label>
				<label class="row">
					<input type="checkbox" bind:checked={avoidCopyNames} />
					Avoid keeping names like “photo (1).jpg” or “Copy of …”
				</label>
			</div>
		</fieldset>
	</div>
	<div class="actions">
		<button
			class="primary"
			disabled={building || (!withDupes && (!withTwins || action === 'hardlink'))}
		>
			{building ? 'Building…' : 'Build plan'}
		</button>
		<span class="hint">You will review every group before anything is changed.</span>
	</div>
</form>

{#if error}<p class="error">{error}</p>{/if}

<h2 class="list-title">Your plans</h2>
{#if plans && plans.length}
	<div class="card table-wrap">
		<table>
			<thead>
				<tr
					><th>Plan</th><th>Created</th><th>Action</th><th>Status</th><th class="r">Groups</th><th
						class="r">Items</th
					><th class="r">Space</th></tr
				>
			</thead>
			<tbody>
				{#each plans as p (p.id)}
					<tr>
						<td><a href="/plans/{p.id}">Plan {p.id}</a></td>
						<td>{ago(p.created)}</td>
						<td>{p.options.action === 'quarantine' ? 'Quarantine' : 'Hard links'}</td>
						<td
							><span
								class={[
									'badge',
									{ acc: p.status === 'draft', ok: p.status === 'done' || p.status === 'purged' }
								]}>{STATUS[p.status] ?? p.status}</span
							></td
						>
						<td class="r num">{count(p.groups)}</td>
						<td class="r num">{count(p.removals)}</td>
						<td class="r num">{bytes(p.bytes)}</td>
					</tr>
				{/each}
			</tbody>
		</table>
	</div>
{:else if plans}
	<p class="card empty">No plan yet.</p>
{/if}

<style>
	form {
		margin-bottom: 28px;
	}
	.grid {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(min(340px, 100%), 1fr));
		gap: 16px 24px;
	}
	fieldset {
		border: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 10px;
		align-content: start;
	}
	fieldset.wide {
		grid-column: 1 / -1;
	}
	legend {
		font-weight: 600;
		margin-bottom: 8px;
		padding: 0;
	}
	.choice {
		display: flex;
		gap: 10px;
		align-items: flex-start;
		padding: 10px 12px;
		border: 1px solid var(--border);
		border-radius: 8px;
		cursor: pointer;
	}
	.choice:has(input:checked) {
		border-color: var(--accent);
		background: var(--accent-soft);
	}
	.choice input {
		margin-top: 3px;
	}
	.choice small {
		display: block;
		color: var(--muted);
		font-size: 12.5px;
	}
	.row {
		display: flex;
		align-items: center;
		gap: 8px;
		flex-wrap: wrap;
	}
	.row.disabled {
		opacity: 0.5;
	}
	.stack {
		display: grid;
		gap: 6px;
		color: var(--muted);
		font-size: 13px;
	}
	textarea {
		font: 12.5px/1.4 var(--mono);
		color: var(--text);
		background: var(--surface);
		border: 1px solid var(--border);
		border-radius: 8px;
		padding: 8px 10px;
		resize: vertical;
	}
	.two {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(min(300px, 100%), 1fr));
		gap: 12px 24px;
	}
	.hint {
		color: var(--muted);
		font-size: 12.5px;
		margin: 0;
	}
	.actions {
		display: flex;
		align-items: center;
		gap: 12px;
		margin-top: 18px;
		flex-wrap: wrap;
	}
	button.primary {
		background: var(--accent);
		border-color: var(--accent);
		color: #fff;
		font-weight: 600;
	}
	button:disabled {
		opacity: 0.55;
		cursor: default;
	}
	.list-title {
		margin-top: 8px;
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
		color: var(--muted);
		font-weight: 600;
	}
	tr:last-child td {
		border-bottom: none;
	}
	.r {
		text-align: right;
	}
</style>
