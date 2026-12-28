<script lang="ts">
	import { onDestroy } from 'svelte';
	import { api, type BackgroundView, type DamagedFile } from '#lib/api.ts';
	import { bytes, count, percent } from '#lib/format.ts';
	import { locale, t } from '#lib/i18n.svelte.ts';
	import { toast } from '#lib/cart.svelte.ts';
	import PathLabel from '#lib/components/PathLabel.svelte';

	let view = $state<BackgroundView | null>(null);
	let list = $state<DamagedFile[] | null>(null);
	let failed = $state<string | null>(null);

	async function refresh() {
		try {
			view = await api.background();
			failed = null;
		} catch (e) {
			failed = (e as Error).message;
		}
	}
	async function loadList() {
		list = await api.damaged().catch(() => []);
	}
	refresh();
	loadList();
	const timer = setInterval(refresh, 5000);
	onDestroy(() => clearInterval(timer));

	async function configure(change: Partial<BackgroundView['config']>) {
		if (!view) return;
		const c = { ...view.config, ...change };
		try {
			await api.setBackground(c);
			view.config = c;
		} catch (e) {
			failed = (e as Error).message;
		}
	}
	async function accept(f: DamagedFile) {
		try {
			await api.acceptDamage(f.entry_id);
			toast(t('integrity.accepted', { name: f.name }));
			await loadList();
			refresh();
		} catch (e) {
			failed = (e as Error).message;
		}
	}

	const DAYS = [30, 90, 180, 365, 0];
	const SPEEDS = [10, 40, 100, 0];
	const date = (s: number) =>
		new Date(s * 1000).toLocaleDateString(locale(), {
			day: 'numeric',
			month: 'long',
			year: 'numeric'
		});
	const phase = $derived.by(() => {
		if (!view) return '';
		if (!view.config.enabled) return t('integrity.state.off');
		if (view.live.paused) return t('integrity.state.paused');
		if (view.live.current) return t('integrity.state.reading');
		if (view.hashed >= view.files) return t('integrity.state.done');
		return t('integrity.state.waiting');
	});
</script>

<h1>{t('integrity.title')}</h1>
<p class="sub">{t('integrity.intro')}</p>

{#if failed}<p class="error">{failed}</p>{/if}

{#if view}
	<section class="card">
		<div class="bars">
			<div>
				<div class="label">
					<b>{t('integrity.hashed')}</b>
					<span
						>{count(view.hashed)} / {count(view.files)} · {percent(view.hashed, view.files)}</span
					>
				</div>
				<div class="bar"><span style:width={percent(view.hashed, view.files)}></span></div>
			</div>
			{#if view.config.verify_days > 0}
				<div>
					<div class="label">
						<b>{t('integrity.checked', { n: view.config.verify_days })}</b>
						<span
							>{count(view.checked)} / {count(view.files)} · {percent(
								view.checked,
								view.files
							)}</span
						>
					</div>
					<div class="bar ok"><span style:width={percent(view.checked, view.files)}></span></div>
				</div>
			{/if}
		</div>
		<p class="state">
			<span class={['pulse', { on: !!view.live.current }]} aria-hidden="true"></span>
			{phase}
			{#if view.live.current}<PathLabel path={view.live.current} reveal={false} />{/if}
		</p>
		{#if view.live.hashed + view.live.verified > 0}
			<p class="muted small">
				{t('integrity.session', {
					hashed: count(view.live.hashed),
					verified: count(view.live.verified),
					size: bytes(view.live.bytes)
				})}
			</p>
		{/if}
		<div class="settings">
			<label
				><input
					type="checkbox"
					checked={view.config.enabled}
					onchange={(e) => configure({ enabled: e.currentTarget.checked })}
				/>
				{t('integrity.enabled')}</label
			>
			<label>
				{t('integrity.verify_every')}
				<select
					value={view.config.verify_days}
					onchange={(e) => configure({ verify_days: Number(e.currentTarget.value) })}
				>
					{#each DAYS as d (d)}
						<option value={d}>{d ? t('integrity.days', { n: d }) : t('integrity.never')}</option>
					{/each}
				</select>
			</label>
			<label>
				{t('integrity.speed')}
				<select
					value={view.config.mib_per_s}
					onchange={(e) => configure({ mib_per_s: Number(e.currentTarget.value) })}
				>
					{#each SPEEDS as v (v)}
						<option value={v}
							>{v ? t('integrity.mibs', { n: v }) : t('integrity.full_speed')}</option
						>
					{/each}
				</select>
			</label>
		</div>
		<p class="muted small">{t('integrity.how')}</p>
	</section>
{:else if !failed}
	<p class="muted">{t('common.loading')}</p>
{/if}

<h2>{t('integrity.damaged_title')}</h2>
{#if list === null}
	<p class="muted">{t('common.loading')}</p>
{:else if list.length === 0}
	<p class="muted">{t('integrity.none')}</p>
{:else}
	<p class="sub">{t('integrity.damaged_intro')}</p>
	<ul class="damaged">
		{#each list as f (f.entry_id)}
			<li>
				<div class="head">
					<b>{f.name}</b>
					<span class="muted">{bytes(f.size)} · {t('integrity.seen', { date: date(f.seen) })}</span>
				</div>
				<PathLabel path={f.path} />
				{#if f.copies.length}
					<p class="good">{t('integrity.copies', { n: f.copies.length })}</p>
					{#each f.copies as c (c.entry_id)}
						<div class="copy"><PathLabel path={c.path} online={c.online || c.remote} /></div>
					{/each}
				{:else}
					<p class="bad">{t('integrity.no_copy')}</p>
				{/if}
				<div class="actions">
					<button onclick={() => accept(f)} title={t('integrity.accept_hint')}
						>{t('integrity.accept')}</button
					>
				</div>
			</li>
		{/each}
	</ul>
{/if}

<style>
	h1 {
		margin: 0;
		font-size: 22px;
	}
	h2 {
		margin: 28px 0 6px;
		font-size: 16px;
	}
	.sub {
		margin: 4px 0 16px;
		color: var(--muted);
		max-width: 75ch;
	}
	.card {
		padding: 16px;
		border: 1px solid var(--border);
		border-radius: var(--radius);
		background: var(--surface);
		display: flex;
		flex-direction: column;
		gap: 12px;
	}
	.bars {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(280px, 1fr));
		gap: 16px;
	}
	.label {
		display: flex;
		justify-content: space-between;
		gap: 8px;
		font-size: 13px;
		margin-bottom: 4px;
		font-variant-numeric: tabular-nums;
	}
	.bar {
		height: 8px;
		border-radius: 4px;
		background: var(--surface-2);
		overflow: hidden;
	}
	.bar span {
		display: block;
		height: 100%;
		background: var(--accent);
	}
	.bar.ok span {
		background: var(--ok);
	}
	.state {
		display: flex;
		align-items: center;
		gap: 8px;
		margin: 0;
		font-size: 13px;
		min-width: 0;
	}
	.pulse {
		width: 8px;
		height: 8px;
		flex: none;
		border-radius: 50%;
		background: var(--muted);
	}
	.pulse.on {
		background: var(--ok);
		animation: pulse 1.2s infinite;
	}
	@keyframes pulse {
		50% {
			opacity: 0.3;
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.pulse.on {
			animation: none;
		}
	}
	.settings {
		display: flex;
		flex-wrap: wrap;
		gap: 10px 20px;
		align-items: center;
		font-size: 13px;
	}
	.settings label {
		display: flex;
		gap: 6px;
		align-items: center;
	}
	.small {
		font-size: 12px;
		margin: 0;
	}
	.error {
		color: var(--bad);
	}
	.damaged {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: 10px;
	}
	.damaged li {
		padding: 12px 14px;
		border: 1px solid var(--border);
		border-inline-start: 4px solid var(--bad);
		border-radius: var(--radius);
		background: var(--surface);
		display: flex;
		flex-direction: column;
		gap: 6px;
		font-size: 13px;
	}
	.head {
		display: flex;
		flex-wrap: wrap;
		gap: 4px 12px;
		align-items: baseline;
	}
	.good {
		margin: 4px 0 0;
		color: var(--ok);
		font-weight: 600;
	}
	.bad {
		margin: 4px 0 0;
		color: var(--bad);
		font-weight: 600;
	}
	.copy {
		padding-inline-start: 12px;
	}
	.actions {
		display: flex;
		gap: 8px;
	}
</style>
