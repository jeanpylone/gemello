<script lang="ts">
	import { onDestroy } from 'svelte';
	import {
		api,
		type FileOp,
		type JobKind,
		type JobView,
		type OpsView,
		type PlanSummary,
		type Settings
	} from '#lib/api.ts';
	import { bytes } from '#lib/format.ts';
	import { locale, t, type Key } from '#lib/i18n.svelte.ts';
	import { cart, toast } from '#lib/cart.svelte.ts';
	import CartPanel from '#lib/components/CartPanel.svelte';
	import PathLabel from '#lib/components/PathLabel.svelte';

	let view = $state<OpsView | null>(null);
	let failed = $state<string | null>(null);
	/** Runs of the cart: moved to quarantine, put back, or emptied. */
	let plans = $state<PlanSummary[]>([]);
	let job = $state<JobView>(null);
	const running = $derived(job !== null && job.finished === null);
	let settings = $state<Settings | null>(null);
	let days = $state(30);
	api.settings().then((s) => {
		settings = s;
		days = s.quarantine_days;
	});
	async function refresh() {
		try {
			const was = running;
			[view, job, plans] = await Promise.all([api.ops(), api.job(), api.plans()]);
			if (was && !running) cart.refresh();
			failed = null;
		} catch (e) {
			failed = (e as Error).message;
		}
	}
	refresh();
	const timer = setInterval(refresh, 2000);
	onDestroy(() => clearInterval(timer));

	const proposed = $derived(view?.ops.filter((o) => o.status === 'proposed') ?? []);
	const active = $derived(
		view?.ops.filter((o) => o.status === 'queued' || o.status === 'running') ?? []
	);
	const past = $derived(
		view?.ops.filter((o) => !['proposed', 'queued', 'running'].includes(o.status)) ?? []
	);

	/** One history, latest first: operations and runs of the cart. */
	type Past = { at: number } & ({ op: FileOp } | { plan: PlanSummary });
	const history = $derived(
		[
			...past.map((op): Past => ({ at: op.finished ?? op.created, op })),
			// Drafts out of the cart: one that never started (Gemello was stopped).
			...plans
				.filter(
					(p) =>
						!p.cart && !(running && job?.plan_id === p.id) && (p.groups > 0 || p.status !== 'draft')
				)
				.map((plan): Past => ({ at: plan.executed ?? plan.created, plan }))
		].sort((a, b) => b.at - a.at)
	);

	let confirming = $state<{ kind: JobKind; id: number } | null>(null);
	async function runCart() {
		await act(() => api.cartExecute());
		await cart.refresh();
	}
	async function confirm() {
		const c = confirming;
		confirming = null;
		if (c) await act(() => api.startJob(c.id, c.kind));
	}
	/** When a plan's quarantine is purged (null: kept until purged by hand). */
	function purgeOn(p: PlanSummary): number | null {
		if (!p.executed || !settings?.quarantine_days || !p.quarantined) return null;
		if (p.status !== 'done' && p.status !== 'partial') return null;
		return p.executed + settings.quarantine_days * 86_400;
	}
	const saveDays = () => save({ quarantine_days: Math.max(0, Math.round(days)) });
	async function save(change: Partial<Settings>) {
		if (!settings) return;
		const next = { ...settings, ...change };
		try {
			await api.saveSettings(next);
			settings = next;
			toast(t('cart.saved'));
		} catch (e) {
			toast((e as Error).message, true);
		}
	}
	const withLinks = (j: { plan_id: number }) =>
		(plans.find((p) => p.id === j.plan_id)?.linked ?? 0) > 0;
	const jobName = (j: { kind: JobKind; plan_id: number }) =>
		t(
			j.kind !== 'execute'
				? `cart.job.${j.kind}`
				: withLinks(j)
					? 'cart.job.links'
					: settings?.trash
						? 'cart.job.trash'
						: 'cart.job.execute'
		);
	const date = (secs: number) =>
		new Date(secs * 1000).toLocaleDateString(locale(), { dateStyle: 'medium' });

	async function act(f: () => Promise<unknown>) {
		try {
			await f();
			await refresh();
		} catch (e) {
			toast((e as Error).message, true);
		}
	}
	const when = (s: number) =>
		new Date(s * 1000).toLocaleString(locale(), {
			day: 'numeric',
			month: 'short',
			hour: '2-digit',
			minute: '2-digit'
		});
	const pc = (o: FileOp) =>
		view?.running && view.running[0] === o.id && o.bytes
			? Math.min(100, (view.running[1] / o.bytes) * 100)
			: 0;
</script>

<svelte:head><title>{t('ops.title')} · Gemello</title></svelte:head>

<h1>{t('ops.title')}</h1>
<p class="sub">{t('ops.intro')}</p>
{#if view && !view.actions}
	<p class="warn">{t('ops.off')}</p>
{/if}
{#if failed}<p class="error">{failed}</p>{/if}

{#snippet line(o: FileOp, kind: 'proposed' | 'active' | 'past')}
	<li class={['op', o.status]}>
		<div class="head">
			<b>{t(`ops.kind.${o.kind}` as Key)}</b>
			{#if o.kind === 'rename' || o.kind === 'mkdir'}<span>« {o.name} »</span>{/if}
			{#if o.count}<span class="muted">{t('home.files', { n: o.count })}</span>{/if}
			{#if o.bytes && o.kind !== 'rename' && o.kind !== 'mkdir'}<span class="muted"
					>{bytes(o.bytes)}</span
				>{/if}
			{#if o.rule}<span class="rule">{t('ops.by_rule', { name: o.rule })}</span>{/if}
			<span class="grow"></span>
			<span class={['status', o.status]}>{t(`ops.status.${o.status}` as Key)}</span>
			<span class="muted when">{when(o.finished ?? o.created)}</span>
		</div>
		{#if o.src}
			<div class="paths">
				<PathLabel path={o.src} online={false} reveal={false} />
				{#if o.dest && o.kind !== 'mkdir' && o.dest !== o.src}<span class="arrow" aria-hidden="true"
						>→</span
					><PathLabel
						path={o.result ?? `${o.dest}${o.subdir ? `/${o.subdir}` : ''}`}
						online={false}
						reveal={false}
					/>{/if}
			</div>
		{:else if o.dest || o.result}
			<div class="paths">
				<PathLabel path={o.result ?? o.dest ?? ''} online={false} reveal={false} />
			</div>
		{/if}
		{#if o.status === 'running' && pc(o)}
			<div class="bar"><span style:width="{pc(o)}%"></span></div>
		{/if}
		{#if o.message}<p class="message">{o.message}</p>{/if}
		<div class="buttons">
			{#if kind === 'proposed'}
				<button class="primary" onclick={() => act(() => api.decideOps([o.id], true))}
					>{t('ops.approve')}</button
				>
				<button onclick={() => act(() => api.decideOps([o.id], false))}>{t('ops.refuse')}</button>
			{:else if kind === 'active'}
				<button onclick={() => act(() => api.cancelOp(o.id))}>{t('common.cancel')}</button>
			{:else if o.can_undo}
				<button onclick={() => act(() => api.undoOp(o.id))}>{t('ops.undo')}</button>
			{/if}
		</div>
	</li>
{/snippet}

{#snippet planLine(p: PlanSummary)}
	<li class="op">
		<div class="head">
			<b>{t(p.linked ? 'cart.job.links' : p.trashed ? 'cart.job.trash' : 'cart.job.execute')}</b>
			<span class="muted">{bytes(p.bytes)}</span>
			<a href="/operations/{p.id}">{t('cart.details')}</a>
			<span class="grow"></span>
			<span class={['status', { done: p.status === 'done' }]}
				>{t(`plans.status.${p.status}` as Key)}</span
			>
			<span class="muted when">{when(p.executed ?? p.created)}</span>
		</div>
		<span class="muted"
			>{[
				t('cart.groups', { n: p.groups }),
				t('cart.removals', { n: p.removals }),
				...(purgeOn(p) ? [t('cart.purged_on', { date: date(purgeOn(p) ?? 0) })] : []),
				...(p.trashed ? [t('cart.in_trash')] : [])
			].join(' · ')}</span
		>
		<div class="buttons">
			{#if confirming?.id === p.id}
				<span>{t(confirming.kind === 'purge' ? 'cart.purge_q' : 'cart.undo_q')}</span>
				<button class="primary" onclick={confirm}>{t('cart.yes')}</button>
				<button onclick={() => (confirming = null)}>{t('common.cancel')}</button>
			{:else}
				{#if ['done', 'partial', 'undo-partial'].includes(p.status)}
					<button
						disabled={!view?.actions || running}
						onclick={() => (confirming = { kind: 'undo', id: p.id })}>{t('cart.undo')}</button
					>
				{/if}
				{#if ['done', 'partial'].includes(p.status) && p.quarantined > 0}
					<button
						disabled={!view?.actions || running}
						onclick={() => (confirming = { kind: 'purge', id: p.id })}>{t('cart.purge')}</button
					>
				{/if}
			{/if}
		</div>
	</li>
{/snippet}

<section>
	<h2>{t('cart.title')}</h2>
	{#if cart.count > 0}
		<CartPanel {settings} allowActions={view?.actions ?? true} {running} onrun={runCart} />
	{:else}
		<p class="muted">
			{t('cart.empty')} · <a href="/cleanup">{t('nav.cleanup')}</a>
		</p>
	{/if}
</section>

{#if proposed.length}
	<section>
		<div class="title">
			<h2>{t('ops.proposed', { n: proposed.length })}</h2>
			<button
				class="primary"
				onclick={() =>
					act(() =>
						api.decideOps(
							proposed.map((o) => o.id),
							true
						)
					)}>{t('ops.approve_all')}</button
			>
			<button
				onclick={() =>
					act(() =>
						api.decideOps(
							proposed.map((o) => o.id),
							false
						)
					)}>{t('ops.refuse_all')}</button
			>
		</div>
		<ul>
			{#each proposed as o (o.id)}{@render line(o, 'proposed')}{/each}
		</ul>
	</section>
{/if}

<section>
	<h2>{t('ops.active')}</h2>
	{#if active.length || running}
		<ul>
			{#if job && running}
				<li class="op running">
					<div class="head">
						<b>{jobName(job)}</b>
						<span class="muted">{job.waiting ? '' : `${job.done} / ${job.total}`}</span>
						<a href="/operations/{job.plan_id}">{t('cart.details')}</a>
						<span class="grow"></span>
						<span class={['status', { running: !job.waiting }]}
							>{t(job.waiting ? 'ops.status.queued' : 'ops.status.running')}</span
						>
					</div>
					{#if job.waiting}
						<span class="muted">{t('ops.waits')}</span>
					{:else}
						<div class="bar">
							<span style:width="{(100 * job.done) / Math.max(1, job.total)}%"></span>
						</div>
						<span class="muted current">{job.current}</span>
					{/if}
				</li>
			{/if}
			{#each active as o (o.id)}{@render line(o, 'active')}{/each}
		</ul>
	{:else}
		<p class="muted">{t('ops.none_active')}</p>
	{/if}
</section>

<section>
	<h2>{t('ops.history')}</h2>
	{#if job && !running && (job.error || job.report) && Date.now() / 1000 - (job.finished ?? 0) < 600}
		<p class={['result', { bad: job.error || job.report?.failed }]}>
			<b>{jobName(job)}</b> ·
			{#if job.error}{job.error}{:else if job.report}
				{t(withLinks(job) ? 'cart.job.result_links' : 'cart.job.result', {
					done: job.report.done,
					skipped: job.report.skipped,
					failed: job.report.failed
				})}{/if}
			<a href="/operations/{job.plan_id}">{t('cart.details')}</a>
		</p>
	{/if}
	{#if history.length}
		<ul>
			{#each history as h ('op' in h ? `o${h.op.id}` : `p${h.plan.id}`)}
				{#if 'op' in h}{@render line(h.op, 'past')}{:else}{@render planLine(h.plan)}{/if}
			{/each}
		</ul>
	{:else}
		<p class="muted">{view ? t('ops.none_past') : t('common.loading')}</p>
	{/if}
	{#if settings?.trash_available}
		<label class="keepfor">
			<input
				type="checkbox"
				checked={settings.trash}
				onchange={(e) => save({ trash: e.currentTarget.checked })}
			/>
			<span>{t('cart.use_trash')}</span>
		</label>
	{/if}
	<div class="keepfor">
		<label for="qdays">{t('cart.keep_for')}</label>
		<input id="qdays" type="number" min="0" max="3650" bind:value={days} />
		<span class="muted">{t('cart.days_hint')}</span>
		<button onclick={saveDays} disabled={!settings || days === settings.quarantine_days}
			>{t('common.save')}</button
		>
	</div>
</section>

<style>
	h1 {
		margin: 0;
		font-size: 22px;
	}
	h2 {
		margin: 0;
		font-size: 16px;
	}
	section {
		margin-top: 22px;
		display: flex;
		flex-direction: column;
		gap: 8px;
	}
	.title {
		display: flex;
		align-items: center;
		gap: 8px;
		flex-wrap: wrap;
	}
	.title h2 {
		margin-inline-end: auto;
	}
	.sub {
		margin: 4px 0 0;
		color: var(--muted);
		max-width: 75ch;
	}
	.warn {
		padding: 8px 12px;
		border-radius: 8px;
		background: var(--dup-soft);
		color: var(--dup-strong);
	}
	.error {
		color: var(--bad);
	}
	ul {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: 6px;
	}
	.op {
		padding: 10px 12px;
		border: 1px solid var(--border);
		border-radius: var(--radius);
		background: var(--surface);
		display: flex;
		flex-direction: column;
		gap: 6px;
		font-size: 13px;
		min-width: 0;
	}
	.op.failed {
		border-inline-start: 4px solid var(--bad);
	}
	.op.proposed {
		border-inline-start: 4px solid var(--accent);
	}
	.head {
		display: flex;
		flex-wrap: wrap;
		align-items: baseline;
		gap: 4px 10px;
	}
	.grow {
		flex: 1;
	}
	.rule {
		padding: 1px 8px;
		border-radius: 10px;
		background: var(--accent-soft);
		font-size: 11px;
	}
	.status {
		font-size: 11px;
		font-weight: 600;
		text-transform: uppercase;
		letter-spacing: 0.03em;
		color: var(--muted);
	}
	.status.done {
		color: var(--ok);
	}
	.status.failed {
		color: var(--bad);
	}
	.status.running {
		color: var(--accent);
	}
	.when {
		font-size: 12px;
	}
	.paths {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 2px 8px;
		min-width: 0;
	}
	.paths :global(.path) {
		max-width: 100%;
	}
	.arrow {
		color: var(--muted);
	}
	.message {
		margin: 0;
		color: var(--bad);
	}
	.bar {
		height: 6px;
		border-radius: 3px;
		background: var(--surface-2);
		overflow: hidden;
	}
	.bar span {
		display: block;
		height: 100%;
		background: var(--accent);
	}
	.buttons {
		display: flex;
		gap: 6px;
	}
	.current {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.result {
		margin: 0;
		padding: 8px 12px;
		border-radius: 8px;
		background: var(--surface-2);
	}
	.result.bad {
		color: var(--bad);
	}
	.keepfor {
		display: flex;
		gap: 10px;
		align-items: center;
		flex-wrap: wrap;
		font-size: 13px;
	}
	.keepfor input[type='number'] {
		width: 6em;
	}
	.buttons:empty {
		display: none;
	}
	.primary {
		background: var(--accent);
		border-color: var(--accent);
		color: #fff;
	}
</style>
