<script lang="ts">
	import {
		api,
		type JobKind,
		type JobView,
		type PlanGroup,
		type PlanSummary,
		type Settings
	} from '#lib/api.ts';
	import { cart, toast } from '#lib/cart.svelte.ts';
	import { bytes } from '#lib/format.ts';
	import { locale, t, type Key } from '#lib/i18n.svelte.ts';
	import PathLabel from '#lib/components/PathLabel.svelte';

	const PAGE = 50;
	let groups = $state<PlanGroup[]>([]);
	let total = $state(0);
	let history = $state<PlanSummary[]>([]);
	let settings = $state<Settings | null>(null);
	let days = $state(30);
	let allowActions = $state(true);
	let job = $state<JobView | null>(null);
	let confirming = $state<null | { kind: JobKind | 'cart'; plan?: PlanSummary }>(null);

	const plan = $derived(cart.view?.plan ?? null);
	const checks = $derived(cart.view?.checks ?? null);
	const running = $derived(job !== null && job.finished === null);

	async function loadGroups(more = false) {
		if (!plan) {
			groups = [];
			total = 0;
			return;
		}
		const v = await api.plan(plan.id, more ? groups.length : 0, PAGE);
		groups = more ? [...groups, ...v.groups] : v.groups;
		total = v.total_groups;
	}
	async function loadHistory() {
		history = (await api.plans()).filter((p) => !p.cart && p.status !== 'draft');
	}
	async function reload() {
		await cart.refresh();
		await Promise.all([loadGroups(), loadHistory()]);
	}

	$effect(() => {
		reload();
		api.settings().then((s) => {
			settings = s;
			days = s.quarantine_days;
		});
		api.config().then((c) => (allowActions = c.allow_actions));
		api.job().then((j) => (job = j));
	});

	// Follow a running job, then show where things stand.
	$effect(() => {
		if (!running) return;
		const timer = setInterval(async () => {
			job = await api.job();
			if (job?.finished !== null) reload();
		}, 1000);
		return () => clearInterval(timer);
	});

	async function keep(itemId: number) {
		if (!plan) return;
		try {
			await api.setKeeper(plan.id, itemId);
			await loadGroups();
		} catch (e) {
			toast((e as Error).message, true);
		}
	}
	async function drop(grp: number) {
		await cart.remove(grp);
		await loadGroups();
	}
	async function clearAll() {
		await api.cartClear();
		await reload();
	}

	async function confirm() {
		const c = confirming;
		confirming = null;
		if (!c) return;
		try {
			if (c.kind === 'cart') await api.cartExecute();
			else if (c.plan) await api.startJob(c.plan.id, c.kind);
			job = await api.job();
		} catch (e) {
			toast((e as Error).message, true);
		}
	}

	async function saveDays() {
		if (!settings) return;
		try {
			await api.saveSettings({ ...settings, quarantine_days: Math.max(0, Math.round(days)) });
			settings = { ...settings, quarantine_days: Math.max(0, Math.round(days)) };
			toast(t('cart.saved'));
		} catch (e) {
			toast((e as Error).message, true);
		}
	}

	/** When a plan's quarantine is purged (null: kept until purged by hand). */
	function purgeOn(p: PlanSummary): number | null {
		if (!p.executed || !settings?.quarantine_days) return null;
		if (p.status !== 'done' && p.status !== 'partial') return null;
		return p.executed + settings.quarantine_days * 86_400;
	}
	const date = (secs: number) =>
		new Date(secs * 1000).toLocaleDateString(locale(), { dateStyle: 'medium' });
	const kindLabel = (k: PlanGroup['kind']): Key =>
		k === 'twin'
			? 'cart.kind.twin'
			: k === 'included'
				? 'cart.kind.included'
				: k === 'purge'
					? 'cart.kind.purge'
					: 'cart.kind.dupe';
</script>

<svelte:head><title>{t('cart.title')} · Gemello</title></svelte:head>

<h1>{t('cart.title')}</h1>
<p class="sub">{t('cart.intro')}</p>

{#if job && (running || (job.finished && Date.now() / 1000 - job.finished < 600))}
	<div class="card jobcard">
		<b>{t(`cart.job.${job.kind}`)}</b>
		{#if running}
			<div class="prog"><i style:width="{(100 * job.done) / Math.max(1, job.total)}%"></i></div>
			<small class="num">{job.done} / {job.total} · {job.current}</small>
		{:else if job.error}
			<p class="error">{job.error}</p>
		{:else if job.report}
			<p class="num">
				{t('cart.job.result', {
					done: job.report.done,
					skipped: job.report.skipped,
					failed: job.report.failed
				})}
				<a href="/plans/{job.plan_id}">{t('cart.details')}</a>
			</p>
		{/if}
	</div>
{/if}

{#if !plan || plan.groups === 0}
	<div class="card empty">
		<h2>{t('cart.empty')}</h2>
		<p>{t('cart.empty_hint')}</p>
		<p class="links">
			<a href="/triage">{t('nav.triage')}</a> · <a href="/tree">{t('nav.explore')}</a>
		</p>
	</div>
{:else}
	<section class="top">
		<div class="card sum">
			<span class="big num">{bytes(plan.bytes)}</span>
			<span class="muted num"
				>{`${t('cart.groups', { n: plan.groups })} · ${t('cart.removals', { n: plan.removals })}`}</span
			>
			<p class="mode">
				{settings?.quarantine_days
					? t('cart.mode', { days: settings.quarantine_days })
					: t('cart.mode_forever')}
			</p>
			{#if !allowActions}
				<p class="warn">{t('cart.actions_off')}</p>
			{/if}
			{#if confirming?.kind === 'cart'}
				<div class="confirm">
					<p>
						{t('cart.confirm', {
							n: plan.removals,
							size: bytes(plan.bytes),
							disks: checks?.disks.length ?? 0
						})}
					</p>
					<button class="primary" onclick={confirm}>{t('cart.confirm_go')}</button>
					<button onclick={() => (confirming = null)}>{t('common.cancel')}</button>
				</div>
			{:else}
				<div class="acts">
					<button
						class="primary"
						disabled={!allowActions || running}
						onclick={() => (confirming = { kind: 'cart' })}
						>{t('cart.execute', { size: bytes(plan.bytes) })}</button
					>
					<button onclick={clearAll} disabled={running}>{t('cart.clear')}</button>
				</div>
			{/if}
		</div>
		{#if checks}
			<div class="card">
				<h2>{t('cart.checks')}</h2>
				<ul class="checks">
					{#if checks.purges > 0}
						<li class="bad">! {t('cart.check_purges', { n: checks.purges })}</li>
					{:else}
						<li class="ok">✓ {t('cart.check_keep')}</li>
					{/if}
					{#if checks.purges < plan.groups}<li class="ok">✓ {t('cart.check_bytes')}</li>{/if}
					{#if checks.offline > 0}
						<li class="bad">! {t('cart.check_offline', { n: checks.offline })}</li>
					{/if}
					{#if checks.kept_on_removable > 0}
						<li class="bad">! {t('cart.check_removable', { n: checks.kept_on_removable })}</li>
					{/if}
				</ul>
				<h3>{t('cart.by_disk')}</h3>
				{#each checks.disks as d (d.volume_id)}
					<div class="disk">
						<span
							>{d.volume} <small>· {d.node}{d.online ? '' : ` · ${t('home.offline')}`}</small></span
						>
						<b class="num">{bytes(d.bytes)}</b>
					</div>
				{/each}
			</div>
		{/if}
	</section>

	<section>
		<h2>{t('cart.contents')}</h2>
		{#each groups as g (g.grp)}
			<article class="card grp">
				<div class="gh">
					<span class={['badge', g.kind === 'purge' && 'purge']}>{t(kindLabel(g.kind))}</span>
					<span class="dup num"
						>{bytes(g.items.filter((i) => i.op !== 'keep').reduce((a, i) => a + i.bytes, 0))}</span
					>
					<button class="link" onclick={() => drop(g.grp)}>{t('cart.remove')}</button>
				</div>
				{#if g.kind === 'purge'}<p class="nokeep">{t('cart.no_copy_kept')}</p>{/if}
				<ul>
					{#each g.items as it (it.id)}
						<li class={it.op === 'keep' ? 'kept' : 'gone'}>
							<span class="tag">{it.op === 'keep' ? t('cart.kept') : t('cart.removed')}</span>
							<PathLabel path={it.path} online={true} />
							{#if it.op === 'keep' && it.reason}
								<small class="why">{t(`reason.${it.reason}` as Key)}</small>
							{/if}
							{#if it.op !== 'keep' && g.kind !== 'included' && g.kind !== 'purge'}
								<button class="link" onclick={() => keep(it.id)}>{t('cart.keep_this')}</button>
							{/if}
						</li>
					{/each}
				</ul>
			</article>
		{/each}
		{#if groups.length < total}
			<button onclick={() => loadGroups(true)}
				>{t('cart.more', { n: total - groups.length })}</button
			>
		{/if}
	</section>
{/if}

<section>
	<h2>{t('cart.history')}</h2>
	<div class="card">
		{#each history as p (p.id)}
			<div class="hrow">
				<span>
					<a href="/plans/{p.id}">{date(p.executed ?? p.created)}</a>
					<small class="num"
						>{`${t('cart.groups', { n: p.groups })} · ${t('cart.removals', { n: p.removals })}`} · {t(
							`plans.status.${p.status}` as Key
						)}{#if purgeOn(p)}
							· {t('cart.purged_on', { date: date(purgeOn(p) ?? 0) })}{/if}</small
					>
				</span>
				<b class="num">{bytes(p.bytes)}</b>
				<span class="hacts">
					{#if confirming?.plan?.id === p.id}
						<span class="muted"
							>{t(confirming.kind === 'purge' ? 'cart.purge_q' : 'cart.undo_q')}</span
						>
						<button class="primary" onclick={confirm}>{t('cart.yes')}</button>
						<button onclick={() => (confirming = null)}>{t('common.cancel')}</button>
					{:else}
						{#if ['done', 'partial', 'undo-partial'].includes(p.status)}
							<button
								disabled={!allowActions || running}
								onclick={() => (confirming = { kind: 'undo', plan: p })}>{t('cart.undo')}</button
							>
						{/if}
						{#if ['done', 'partial'].includes(p.status)}
							<button
								disabled={!allowActions || running}
								onclick={() => (confirming = { kind: 'purge', plan: p })}>{t('cart.purge')}</button
							>
						{/if}
					{/if}
				</span>
			</div>
		{:else}
			<p class="muted">{t('cart.no_history')}</p>
		{/each}
		<div class="keepfor">
			<label for="qdays">{t('cart.keep_for')}</label>
			<input id="qdays" type="number" min="0" max="3650" bind:value={days} />
			<span class="muted">{t('cart.days_hint')}</span>
			<button onclick={saveDays} disabled={!settings || days === settings.quarantine_days}
				>{t('common.save')}</button
			>
		</div>
	</div>
</section>

<style>
	section {
		margin-bottom: 28px;
	}
	h2 {
		font-size: 15px;
		margin: 0 0 10px;
	}
	h3 {
		font-size: 13px;
		margin: 14px 0 4px;
		color: var(--muted);
	}
	.muted {
		color: var(--muted);
	}
	.top {
		display: grid;
		grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
		gap: 16px;
	}
	@media (max-width: 800px) {
		.top {
			grid-template-columns: 1fr;
		}
	}
	.sum {
		display: flex;
		flex-direction: column;
		gap: 4px;
	}
	.big {
		font-size: 44px;
		font-weight: 800;
		line-height: 1.05;
	}
	.mode {
		font-size: 13px;
		color: var(--muted);
		margin: 6px 0 0;
	}
	.warn {
		color: var(--dup);
		font-size: 13px;
		margin: 6px 0 0;
	}
	.acts,
	.confirm {
		display: flex;
		gap: 8px;
		flex-wrap: wrap;
		align-items: center;
		margin-top: 14px;
	}
	.confirm {
		background: var(--accent-soft);
		border-radius: 8px;
		padding: 10px 12px;
	}
	.confirm p {
		margin: 0 0 4px;
		width: 100%;
	}
	button.primary {
		background: var(--accent);
		border-color: var(--accent);
		color: #fff;
		font-weight: 600;
	}
	.checks {
		list-style: none;
		padding: 0;
		margin: 0;
		display: grid;
		gap: 4px;
		font-size: 13.5px;
	}
	.checks .ok {
		color: var(--ok);
	}
	.checks .bad {
		color: var(--dup);
	}
	.disk,
	.hrow {
		display: flex;
		gap: 12px;
		align-items: center;
		justify-content: space-between;
		padding: 7px 0;
		border-top: 1px solid var(--border);
		font-size: 13.5px;
	}
	.disk small,
	.hrow small {
		color: var(--muted);
	}
	.hrow > span:first-child {
		display: flex;
		flex-direction: column;
		flex: 1;
	}
	.hacts {
		display: flex;
		gap: 6px;
		align-items: center;
		flex-wrap: wrap;
		justify-content: flex-end;
	}
	.grp {
		margin-bottom: 10px;
	}
	.badge.purge {
		color: #c92a2a;
		background: color-mix(in srgb, #e03131 12%, transparent);
	}
	.nokeep {
		margin: 4px 0;
		color: #c92a2a;
		font-size: 13px;
		font-weight: 600;
	}
	.gh {
		display: flex;
		gap: 10px;
		align-items: center;
		margin-bottom: 8px;
	}
	.gh .link {
		margin-inline-start: auto;
	}
	.grp ul {
		list-style: none;
		padding: 0;
		margin: 0;
		display: grid;
		gap: 4px;
	}
	.grp li {
		display: flex;
		gap: 8px;
		align-items: center;
		font-size: 13px;
	}
	.tag {
		font-size: 11.5px;
		font-weight: 700;
		border-radius: 5px;
		padding: 1px 7px;
		flex: none;
	}
	.kept .tag {
		background: color-mix(in srgb, var(--ok) 15%, transparent);
		color: var(--ok);
	}
	.gone .tag {
		background: var(--dup-soft);
		color: var(--dup);
	}
	.link {
		background: none;
		border: 0;
		color: var(--accent);
		cursor: pointer;
		font-size: 12.5px;
		padding: 2px 4px;
		white-space: nowrap;
	}
	.why {
		color: var(--muted);
		font-size: 12px;
		white-space: nowrap;
	}
	.grp li .link {
		margin-inline-start: auto;
	}
	.dup {
		color: var(--dup);
		font-weight: 600;
	}
	.empty {
		text-align: center;
		padding: 32px;
	}
	.jobcard {
		margin-bottom: 16px;
	}
	.prog {
		height: 6px;
		border-radius: 4px;
		background: var(--surface-2);
		overflow: hidden;
		margin: 8px 0 4px;
	}
	.prog i {
		display: block;
		height: 100%;
		background: var(--accent);
	}
	.keepfor {
		display: flex;
		gap: 10px;
		align-items: center;
		flex-wrap: wrap;
		padding-top: 12px;
		margin-top: 6px;
		border-top: 1px solid var(--border);
		font-size: 13.5px;
	}
	.keepfor input {
		width: 6em;
	}
</style>
