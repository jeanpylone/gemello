<script lang="ts">
	import { goto } from '$app/navigation';
	import { api, type PlanOptions, type PlanSummary } from '#lib/api.ts';
	import { ago, bytes, count } from '#lib/format.ts';
	import { t, th, type Key } from '#lib/i18n.svelte.ts';
	import en from '#lib/i18n/en.ts';

	// Minimum sizes: `n` of `unit` (0 = any size).
	const SIZES = [
		{ n: 0, unit: '', value: 1 },
		{ n: 1, unit: 'MiB', value: 1 << 20 },
		{ n: 10, unit: 'MiB', value: 10 << 20 },
		{ n: 100, unit: 'MiB', value: 100 << 20 },
		{ n: 1, unit: 'GiB', value: 1 << 30 }
	];
	const sizeLabel = (s: (typeof SIZES)[number]) =>
		s.n ? t('plans.size.min', { size: `${count(s.n)} ${s.unit}` }) : t('plans.size.any');

	/** Label for an API enum value, falling back to the raw value. */
	function label(prefix: string, v: string): string {
		const k = `${prefix}.${v}`;
		return k in en ? t(k as Key) : v;
	}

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
</script>

<svelte:head><title>{t('plans.title')} · Gemello</title></svelte:head>

<h1>{t('plans.title')}</h1>
<p class="sub">{t('plans.intro')}</p>

<form class="card" onsubmit={build}>
	<h2>{t('plans.new')}</h2>
	<div class="grid">
		<fieldset>
			<legend>{t('plans.action')}</legend>
			<label class="choice">
				<input type="radio" bind:group={action} value="quarantine" />
				<span
					><strong>{t('plans.action.quarantine')}</strong><small
						>{@html th('plans.action.quarantine_desc')}</small
					></span
				>
			</label>
			<label class="choice">
				<input type="radio" bind:group={action} value="hardlink" />
				<span
					><strong>{t('plans.action.hardlink')}</strong><small
						>{t('plans.action.hardlink_desc')}</small
					></span
				>
			</label>
		</fieldset>

		<fieldset>
			<legend>{t('plans.include')}</legend>
			<label class={['row', { disabled: action === 'hardlink' }]}>
				<input type="checkbox" bind:checked={withTwins} disabled={action === 'hardlink'} />
				{t('plans.include.twins')}
				<select bind:value={twinsMin} disabled={!withTwins || action === 'hardlink'}>
					{#each SIZES as s (s.value)}<option value={s.value}>{sizeLabel(s)}</option>{/each}
				</select>
			</label>
			<label class={['row', { disabled: action === 'hardlink' }]}>
				<input type="checkbox" bind:checked={withIncluded} disabled={action === 'hardlink'} />
				{t('plans.include.included')}
			</label>
			<label class="row">
				<input type="checkbox" bind:checked={withDupes} />
				{t('plans.include.dupes')}
				<select bind:value={dupesMin} disabled={!withDupes}>
					{#each SIZES as s (s.value)}<option value={s.value}>{sizeLabel(s)}</option>{/each}
				</select>
			</label>
			<p class="hint">{t('plans.include.hint')}</p>
		</fieldset>

		<fieldset class="wide">
			<legend>{t('plans.keep')}</legend>
			<div class="two">
				<label class="stack">
					{t('plans.prefer')}
					<textarea bind:value={prefer} rows="3" placeholder="/share/Photos"></textarea>
				</label>
				<label class="stack">
					{t('plans.avoid')}
					<textarea bind:value={avoid} rows="3" placeholder="/share/Backup&#10;/home/me/Downloads"
					></textarea>
				</label>
			</div>
			<div class="two">
				<label class="row">
					{t('plans.tie')}
					<select bind:value={tie}>
						<option value="oldest">{t('plans.tie.oldest')}</option>
						<option value="newest">{t('plans.tie.newest')}</option>
						<option value="shortest">{t('plans.tie.shortest')}</option>
					</select>
				</label>
				<label class="row">
					<input type="checkbox" bind:checked={avoidCopyNames} />
					{t('plans.avoid_copy_names')}
				</label>
			</div>
		</fieldset>
	</div>
	<div class="actions">
		<button
			class="primary"
			disabled={building || (!withDupes && (!withTwins || action === 'hardlink'))}
		>
			{building ? t('plans.building') : t('plans.build')}
		</button>
		<span class="hint">{t('plans.build.hint')}</span>
	</div>
</form>

{#if error}<p class="error">{error}</p>{/if}

<h2 class="list-title">{t('plans.yours')}</h2>
{#if plans && plans.length}
	<div class="card table-wrap">
		<table>
			<thead>
				<tr>
					<th>{t('plans.col.plan')}</th>
					<th>{t('plans.col.created')}</th>
					<th>{t('plans.col.action')}</th>
					<th>{t('plans.col.status')}</th>
					<th class="r">{t('plans.col.groups')}</th>
					<th class="r">{t('plans.col.items')}</th>
					<th class="r">{t('plans.col.space')}</th>
				</tr>
			</thead>
			<tbody>
				{#each plans as p (p.id)}
					<tr>
						<td><a href="/plans/{p.id}">{t('plan.title', { id: String(p.id) })}</a></td>
						<td>{ago(p.created)}</td>
						<td>{label('plans.action', p.options.action)}</td>
						<td
							><span
								class={[
									'badge',
									{ acc: p.status === 'draft', ok: p.status === 'done' || p.status === 'purged' }
								]}>{label('plans.status', p.status)}</span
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
	<p class="card empty">{t('plans.empty')}</p>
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
		text-align: start;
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
		text-align: end;
	}
</style>
