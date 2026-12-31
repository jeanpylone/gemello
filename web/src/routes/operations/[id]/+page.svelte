<script lang="ts">
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { api, type JobKind, type JobView, type PlanGroup, type PlanView } from '#lib/api.ts';
	import { ago, bytes, count } from '#lib/format.ts';
	import PathLabel from '#lib/components/PathLabel.svelte';
	import { t, th, type Key } from '#lib/i18n.svelte.ts';
	import en from '#lib/i18n/en.ts';

	const id = $derived(Number(page.params.id));
	const PAGE = 50;

	let view = $state<PlanView | null>(null);
	let groups = $state<PlanGroup[]>([]);
	let allowActions = $state(false);
	let job = $state<JobView>(null);
	let error = $state<string | null>(null);
	let confirming = $state<JobKind | null>(null);

	async function load(reset = true) {
		try {
			const v = await api.plan(
				id,
				reset ? 0 : groups.length,
				reset ? Math.max(PAGE, groups.length) : PAGE
			);
			view = v;
			groups = reset ? v.groups : [...groups, ...v.groups];
		} catch (e) {
			error = (e as Error).message;
		}
	}

	$effect(() => {
		void id;
		load();
		api.config().then((c) => (allowActions = c.allow_actions));
		pollJob();
	});

	let timer: ReturnType<typeof setTimeout> | undefined;
	async function pollJob() {
		clearTimeout(timer);
		try {
			job = await api.job();
		} catch {
			job = null;
		}
		const running = job && job.plan_id === id && !job.finished;
		if (running) {
			timer = setTimeout(pollJob, 700);
		} else if (job && job.plan_id === id && job.finished && view?.summary.status.endsWith('ing')) {
			load();
		}
	}
	$effect(() => () => clearTimeout(timer));

	const running = $derived(job !== null && job.plan_id === id && !job.finished);
	const draft = $derived(view?.summary.status === 'draft');

	async function setKeeper(itemId: number) {
		error = null;
		try {
			await api.setKeeper(id, itemId);
			await load();
		} catch (e) {
			error = (e as Error).message;
		}
	}
	async function toggle(g: PlanGroup) {
		try {
			await api.setExcluded(id, g.grp, !g.excluded);
			await load();
		} catch (e) {
			error = (e as Error).message;
		}
	}
	async function start(kind: JobKind) {
		confirming = null;
		error = null;
		try {
			await api.startJob(id, kind);
			setTimeout(async () => {
				await pollJob();
				await load();
			}, 300);
		} catch (e) {
			error = (e as Error).message;
		}
	}
	async function remove() {
		await api.deletePlan(id);
		goto('/operations');
	}

	/** Label for an API enum value, falling back to the raw value. */
	function label(prefix: string, v: string): string {
		const k = `${prefix}.${v}`;
		return k in en ? t(k as Key) : v;
	}
</script>

<svelte:head><title>{t('plan.title', { id: String(id) })} · Gemello</title></svelte:head>

<a class="back" href="/operations">← {t('ops.title')}</a>

{#if view}
	{@render header(view)}

	{#if running && job}
		<div class="card progress">
			<div class="bar">
				<span style:width="{job.total ? (100 * job.done) / job.total : 0}%"></span>
			</div>
			<span class="num">{job.done} / {job.total}</span>
			<span class="mono current" title={job.current}>{job.current}</span>
		</div>
	{:else if job && job.plan_id === id && job.finished}
		<p class={['result', { bad: job.error || (job.report && job.report.failed) }]}>
			{#if job.error}
				✗ {job.error}
			{:else if job.report}
				✓ {t('plan.report', {
					kind: label('plan.job', job.kind),
					done: job.report.done,
					skipped: job.report.skipped,
					failed: job.report.failed,
					size: bytes(job.report.bytes)
				})}
				{#each job.report.warnings as w (w)}<br />⚠ {w}{/each}
			{/if}
		</p>
	{/if}

	{#if error}<p class="error">{error}</p>{/if}

	<div class="groups">
		{#each groups as g (g.grp)}
			<article class={['card', 'group', { excluded: g.excluded }]}>
				<div class="ghead">
					<span class="badge">{label('plan.kind', g.kind)}</span>
					<span class="num muted">{bytes(g.bytes)}</span>
					{#if draft}
						<label class="include">
							<input type="checkbox" checked={!g.excluded} onchange={() => toggle(g)} />
							{t('plan.include')}
						</label>
					{/if}
				</div>
				<ul>
					{#each g.items as it (it.id)}
						<li class={['op-' + it.op]}>
							{#if draft && !g.excluded}
								<input
									type="radio"
									name="keep-{g.grp}"
									checked={it.op === 'keep'}
									onchange={() => setKeeper(it.id)}
									title={t('plan.keep_this')}
								/>
							{/if}
							<span class="op">{label('plan.op', it.op)}</span>
							<PathLabel path={it.path} />
							{#if it.status !== 'planned' && it.op !== 'keep'}
								<span
									class={[
										'badge',
										{
											ok: it.status === 'done' || it.status === 'purged',
											dup: it.status === 'failed' || it.status === 'skipped'
										}
									]}
									title={it.message ?? ''}>{label('plan.item', it.status)}</span
								>
							{/if}
						</li>
						{#if it.message && it.op !== 'keep'}<li class="msg">{it.message}</li>{/if}
					{/each}
				</ul>
			</article>
		{:else}
			<p class="card empty">{t('plan.nothing')}</p>
		{/each}
	</div>
	{#if groups.length < view.total_groups}
		<div class="more"><button onclick={() => load(false)}>{t('plan.more')}</button></div>
	{/if}
{:else if error}
	<p class="error">{error}</p>
{/if}

{#snippet header(v: PlanView)}
	<div class="top">
		<div>
			<h1>{t('plan.title', { id: String(v.summary.id) })}</h1>
			<p class="sub">
				{@html th('plan.sub', {
					action: label('plans.action', v.summary.options.action),
					ago: ago(v.summary.created),
					status: label('plan.status', v.summary.status)
				})}
			</p>
		</div>
		<div class="figures">
			<div>
				<span class="num big dup">{bytes(v.summary.bytes)}</span><span class="label"
					>{t('plan.to_reclaim')}</span
				>
			</div>
			<div>
				<span class="num big">{count(v.summary.removals)}</span><span class="label"
					>{t('plan.items_in_groups', { n: v.summary.groups })}</span
				>
			</div>
		</div>
	</div>

	{#if !allowActions && ['draft', 'done', 'partial', 'undo-partial'].includes(v.summary.status)}
		<p class="note">{@html th('plan.readonly', { id: String(v.summary.id) })}</p>
	{/if}

	<div class="toolbar">
		{#if confirming}
			<span class="confirm">{t(`plan.confirm.${confirming}`)}</span>
			<button
				class={confirming === 'purge' ? 'danger' : 'primary'}
				onclick={() => confirming && start(confirming)}>{t('plan.confirm')}</button
			>
			<button onclick={() => (confirming = null)}>{t('common.cancel')}</button>
		{:else}
			{#if v.summary.status === 'draft' || v.summary.status === 'partial'}
				<button
					class="primary"
					disabled={!allowActions || running || v.summary.removals === 0}
					onclick={() => (confirming = 'execute')}
				>
					{v.summary.status === 'partial'
						? t('plan.retry')
						: t(
								v.summary.options.action === 'quarantine'
									? 'plan.apply.quarantine'
									: v.summary.options.action === 'hardlink'
										? 'plan.apply.hardlink'
										: 'cart.execute_links',
								{ n: v.summary.removals, size: bytes(v.summary.bytes) }
							)}
				</button>
			{/if}
			{#if ['done', 'partial', 'undo-partial'].includes(v.summary.status)}
				<button disabled={!allowActions || running} onclick={() => (confirming = 'undo')}
					>{t('plan.undo')}</button
				>
			{/if}
			{#if (v.summary.status === 'done' || v.summary.status === 'partial') && v.summary.quarantined > 0}
				<button
					class="danger"
					disabled={!allowActions || running}
					onclick={() => (confirming = 'purge')}
				>
					{t('plan.purge', { size: bytes(v.summary.quarantined_bytes) })}
				</button>
			{/if}
			{#if v.summary.status === 'draft'}
				<button onclick={remove}>{t('plan.delete')}</button>
			{/if}
			{#if v.summary.trashed}<span class="muted">{t('cart.in_trash')}</span>{/if}
			{#each ['csv', 'json'] as const as f (f)}
				<a href={api.planExportUrl(v.summary.id, f)} download
					>{t('cart.export', { format: f.toUpperCase() })}</a
				>
			{/each}
		{/if}
	</div>
{/snippet}

<style>
	.back {
		display: inline-block;
		margin-bottom: 12px;
		font-size: 13px;
	}
	.top {
		display: flex;
		flex-wrap: wrap;
		justify-content: space-between;
		gap: 16px;
	}
	.figures {
		display: flex;
		gap: 32px;
	}
	.figures div {
		display: grid;
		text-align: end;
	}
	.big {
		font-size: 24px;
		font-weight: 700;
	}
	.dup {
		color: var(--dup);
	}
	.label,
	.muted {
		color: var(--muted);
		font-size: 12.5px;
	}
	.note {
		background: var(--accent-soft);
		color: var(--text);
		padding: 10px 14px;
		border-radius: 8px;
		font-size: 13px;
	}
	.toolbar {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
		align-items: center;
		margin: 16px 0 20px;
	}
	.confirm {
		font-weight: 600;
	}
	button.primary {
		background: var(--accent);
		border-color: var(--accent);
		color: #fff;
		font-weight: 600;
	}
	button.danger {
		border-color: var(--dup);
		color: var(--dup);
	}
	button:disabled {
		opacity: 0.5;
		cursor: default;
	}
	.progress {
		display: flex;
		align-items: center;
		gap: 12px;
		margin-bottom: 16px;
	}
	.bar {
		flex: 0 0 200px;
		height: 8px;
		background: var(--surface-2);
		border-radius: 4px;
		overflow: hidden;
	}
	.bar span {
		display: block;
		height: 100%;
		background: var(--accent);
		transition: width 0.3s;
	}
	.current {
		color: var(--muted);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		min-width: 0;
	}
	.result {
		padding: 10px 14px;
		border-radius: 8px;
		background: var(--surface-2);
		color: var(--ok);
	}
	.result.bad {
		color: var(--dup);
	}
	.groups {
		display: grid;
		gap: 12px;
	}
	.group.excluded {
		opacity: 0.55;
	}
	.ghead {
		display: flex;
		align-items: center;
		gap: 10px;
		margin-bottom: 8px;
	}
	.include {
		margin-inline-start: auto;
		display: flex;
		gap: 6px;
		align-items: center;
		color: var(--muted);
		font-size: 13px;
	}
	ul {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 4px;
	}
	li {
		display: flex;
		align-items: center;
		gap: 8px;
		min-width: 0;
	}
	li :global(.path) {
		flex: 1;
		min-width: 0;
	}
	.op {
		flex: none;
		width: 78px;
		font-size: 11.5px;
		font-weight: 600;
		text-transform: uppercase;
		letter-spacing: 0.03em;
	}
	.op-keep .op {
		color: var(--ok);
	}
	.op-quarantine .op,
	.op-hardlink .op,
	.op-reflink .op,
	.op-symlink .op {
		color: var(--dup);
	}
	li.msg {
		padding-inline-start: 110px;
		color: var(--muted);
		font-size: 12px;
	}
	.more {
		text-align: center;
		margin-top: 16px;
	}
</style>
