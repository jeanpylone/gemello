<script lang="ts">
	import {
		api,
		type HubOptions,
		type SystemAction,
		type SystemStatus,
		type UpdateSettings
	} from '#lib/api.ts';
	import { toast } from '#lib/cart.svelte.ts';
	import { ago, bytes, duration, time } from '#lib/format.ts';
	import { t, th, type Key } from '#lib/i18n.svelte.ts';
	import en from '#lib/i18n/en.ts';

	let status = $state<SystemStatus | null>(null);
	let error = $state<string | null>(null);
	let pending = $state<SystemAction | null>(null);

	type Supervised = Extract<SystemStatus, { supervised: true }>;
	const sup = $derived(status?.supervised ? (status as Supervised) : null);

	async function refresh() {
		try {
			status = await api.system();
			error = null;
		} catch (e) {
			error = (e as Error).message;
		}
	}

	$effect(() => {
		refresh();
		const t = setInterval(refresh, 3000);
		return () => clearInterval(t);
	});

	async function act(action: SystemAction, version?: string) {
		pending = action;
		try {
			await api.systemRequest(action, version);
			setTimeout(refresh, 800);
		} catch (e) {
			error = (e as Error).message;
		} finally {
			setTimeout(() => (pending = null), 1500);
		}
	}

	/** An API enum value through `<prefix>.<value>`, or the raw value if unknown. */
	function label(prefix: string, value: string): string {
		const k = `${prefix}.${value}`;
		return k in en ? t(k as Key) : value;
	}
	/** "Version X is available (released …)." with the details muted. */
	function available(a: { version: string; released: number; source: string }): string {
		const details = th('system.released', { ago: ago(a.released), source: a.source });
		return th('system.available', { version: a.version, details: '{details}' }).replace(
			'{details}',
			`<span class="muted">${details}</span>`
		);
	}
	const now = () => Date.now() / 1000;

	// How the hub works: settings, not start flags.
	let options = $state<(HubOptions & { watching: boolean }) | null>(null);
	api.options().then((o) => (options = o));
	// Updates: a setting too (the daemon's flags until it is saved).
	let updates = $state<UpdateSettings | null>(null);
	api.updates().then((u) => (updates = u));
	const FREQUENCIES = [60, 360, 1440];
	async function setUpdates(change: Partial<UpdateSettings>) {
		const next: UpdateSettings = {
			policy: updates?.policy ?? sup?.policy ?? 'notify',
			check_minutes: updates?.check_minutes ?? 60,
			...change
		};
		try {
			await api.setUpdates(next);
			updates = next;
			await api.systemRequest('settings');
			toast(t('options.saved'));
			setTimeout(refresh, 800);
		} catch (e) {
			toast((e as Error).message, true);
		}
	}

	// Once a week, on the desktop (or in the log, a NAS) of the machine running Gemello.
	let weekly = $state<{ place: 'desktop' | 'qts' | null; on: boolean } | null>(null);
	api
		.weekly()
		.then((w) => (weekly = w))
		.catch(() => {});
	async function setWeekly(e: Event & { currentTarget: HTMLInputElement }) {
		const box = e.currentTarget;
		const on = box.checked;
		try {
			// The hub puts the figures in.
			const text = t('week.notice', { size: '{size}', change: '{change}' });
			await api.setWeekly(on ? { title: t('week.notice_title'), text } : null);
			if (weekly) weekly.on = on;
			toast(t('options.saved'));
		} catch (err) {
			box.checked = !on;
			toast((err as Error).message, true);
		}
	}

	async function setOption(key: keyof HubOptions, value: boolean) {
		if (!options) return;
		const next = { actions: options.actions, watch: options.watch, [key]: value };
		try {
			await api.setOptions(next);
			options = { ...options, ...next };
			toast(t('options.saved'));
		} catch (e) {
			toast((e as Error).message, true);
		}
	}
</script>

<svelte:head><title>{t('system.title')} · Gemello</title></svelte:head>

<h1>{t('system.title')}</h1>
<p class="sub">{t('system.intro')}</p>

{#if error}<p class="error">{error}</p>{/if}

{#if options}
	<section class="card options">
		<h2>{t('options.title')}</h2>
		<label class="option">
			<input
				type="checkbox"
				checked={options.actions}
				onchange={(e) => setOption('actions', e.currentTarget.checked)}
			/>
			<span>
				<b>{t('options.actions')}</b>
				<small class="muted">{t('options.actions_hint')}</small>
			</span>
		</label>
		<label class="option">
			<input
				type="checkbox"
				checked={options.watch}
				onchange={(e) => setOption('watch', e.currentTarget.checked)}
			/>
			<span>
				<b>{t('options.watch')}</b>
				<small class="muted"
					>{t('options.watch_hint')}{#if options.watch !== options.watching}
						<b class="restart">{t('options.restart')}</b>
						{#if sup}<button class="small-btn" onclick={() => act('restart')}
								>{t('system.restart')}</button
							>{/if}{/if}</small
				>
			</span>
		</label>
		{#if weekly?.place}
			<label class="option">
				<input type="checkbox" checked={weekly.on} onchange={setWeekly} />
				<span>
					<b>{t('options.weekly')}</b>
					<small class="muted"
						>{t(weekly.place === 'qts' ? 'options.weekly_hint_nas' : 'options.weekly_hint')}</small
					>
				</span>
			</label>
		{/if}
	</section>
{/if}

{#if status && !status.supervised}
	<div class="card">
		<h2>{t('system.not_supervised')}</h2>
		<p>
			{@html th('system.not_supervised_text', { version: status.version, cmd: 'gemello daemon' })}
		</p>
		<p class="muted">
			{@html th('system.start_with', {
				daemon: 'gemello daemon --source /path/to/releases',
				serve: 'gemello serve'
			})}
		</p>
	</div>
{:else if sup}
	<section class="tiles">
		<div class="card tile">
			<span class="label">{t('system.service')}</span>
			<span
				class={[
					'value',
					{
						ok: sup.state === 'running' && sup.worker?.healthy,
						warn: ['probation', 'updating', 'starting'].includes(sup.state),
						bad: ['degraded', 'restarting'].includes(sup.state)
					}
				]}>{label('system.state', sup.state)}</span
			>
			<span class="hint">
				{#if sup.worker}
					{t('system.worker', {
						version: sup.worker.version,
						uptime: duration(now() - sup.worker.started_at),
						pid: String(sup.worker.pid)
					})}
				{:else}
					{sup.last_exit
						? t('system.worker_down_exit', { exit: sup.last_exit })
						: t('system.worker_down')}
				{/if}
			</span>
		</div>
		<div class="card tile">
			<span class="label">{t('system.health')}</span>
			<span class={['value', { ok: sup.worker?.healthy, bad: sup.worker && !sup.worker.healthy }]}>
				{sup.worker?.healthy ? t('system.healthy') : t('system.not_responding')}
			</span>
			<span class="hint">
				{sup.worker?.last_health_ok
					? t('system.last_health', { ago: ago(sup.worker.last_health_ok) })
					: t('system.no_answer')}
				· {t('system.restarts', { n: sup.restarts })}
				{#if sup.worker?.rss_bytes}· {t('system.ram', { size: bytes(sup.worker.rss_bytes) })}{/if}
			</span>
		</div>
		<div class="card tile">
			<span class="label">{t('system.index')}</span>
			<span class={['value', { ok: sup.integrity?.ok, bad: sup.integrity && !sup.integrity.ok }]}>
				{sup.index_bytes !== null ? bytes(sup.index_bytes) : '—'}
			</span>
			<span class="hint">
				{sup.disk_free_bytes !== null ? t('system.free', { size: bytes(sup.disk_free_bytes) }) : ''}
				· {sup.integrity
					? sup.integrity.ok
						? t('system.integrity.ok', { ago: ago(sup.integrity.at) })
						: t('system.integrity.failed', { message: sup.integrity.message })
					: t('system.integrity.none')}
			</span>
		</div>
	</section>

	<section class="card update">
		<div class="row">
			<div>
				<h2>{t('system.updates')}</h2>
				{#if sup.policy === 'off'}
					<p class="muted">{t('system.updates_off')}</p>
				{:else if sup.available}
					<p>{@html available(sup.available)}</p>
					{#if sup.available.schema_change}
						<p class="muted">{t('system.schema_change')}</p>
					{/if}
				{:else}
					<p>
						{t('system.up_to_date', { version: sup.current ?? '?' })}
						<span class="muted">{t('system.last_check', { ago: ago(sup.last_check) })}</span>
					</p>
				{/if}
				<div class="policy">
					<label>
						{t('system.updates_mode')}
						<select
							value={updates?.policy ?? sup.policy}
							onchange={(e) =>
								setUpdates({ policy: e.currentTarget.value as UpdateSettings['policy'] })}
						>
							{#each ['notify', 'auto', 'off'] as p (p)}
								<option value={p}>{label('system.policy', p)}</option>
							{/each}
						</select>
					</label>
					{#if (updates?.policy ?? sup.policy) !== 'off'}
						<label>
							{t('system.updates_every')}
							<select
								value={updates?.check_minutes ?? 60}
								onchange={(e) => setUpdates({ check_minutes: Number(e.currentTarget.value) })}
							>
								{#each FREQUENCIES as m (m)}
									<option value={m}>{t(`system.every.${m}` as Key)}</option>
								{/each}
							</select>
						</label>
					{/if}
				</div>
				<p class="muted small">
					{@html th('system.mode', { mode: label('system.policy', sup.policy) })}
					{#if sup.sources.length === 0}{@html th('system.no_source', { flag: '--source' })}{/if}
				</p>
			</div>
			<div class="actions">
				{#if sup.available}
					<button
						class="primary"
						disabled={pending !== null || sup.state === 'probation' || sup.state === 'updating'}
						onclick={() => act('install', sup.available?.version)}
					>
						{pending === 'install'
							? t('system.installing')
							: t('system.install', { version: sup.available.version })}
					</button>
				{/if}
				{#if sup.policy !== 'off'}
					<button disabled={pending !== null} onclick={() => act('check')}>
						{pending === 'check' ? t('system.checking') : t('system.check_now')}
					</button>
				{/if}
			</div>
		</div>
		{#if sup.last_update}
			<p class={['result', { okline: sup.last_update.ok, badline: !sup.last_update.ok }]}>
				{sup.last_update.ok ? '✓' : '✗'}
				{sup.last_update.from ?? '?'} → {sup.last_update.to}: {sup.last_update.message}
				<span class="muted">({ago(sup.last_update.at)})</span>
			</p>
		{/if}
		{#each sup.check_problems as p (p)}<p class="result badline small">⚠ {p}</p>{/each}
	</section>

	<section class="cols">
		<div class="card">
			<h2>{t('system.versions')}</h2>
			<ul class="versions">
				{#each [...sup.installed].reverse() as v (v)}
					<li class="mono">
						{v}
						{#if v === sup.current}<span class="badge acc">{t('system.current')}</span>{/if}
						{#if v === sup.previous}<span class="badge">{t('system.previous')}</span>{/if}
						{#if v === sup.daemon_version}<span class="badge">{t('system.bootstrap')}</span>{/if}
					</li>
				{/each}
				{#each sup.bad as v (v)}
					<li class="mono muted">{v} <span class="badge dup">{t('system.blocked')}</span></li>
				{/each}
			</ul>
			<div class="actions left">
				<button disabled={pending !== null} onclick={() => act('restart')}
					>{t('system.restart')}</button
				>
				{#if sup.previous}
					<button disabled={pending !== null} onclick={() => act('rollback')}>
						{t('system.rollback', { version: sup.previous })}
					</button>
				{/if}
			</div>
		</div>
		<div class="card">
			<h2>{t('system.events')}</h2>
			<ol class="events">
				{#each sup.events.slice(0, 30) as e, i (i)}
					<li class={e.level}>
						<time class="mono" title={time(e.at)}>{ago(e.at)}</time>
						<span>{e.message}</span>
					</li>
				{/each}
			</ol>
		</div>
	</section>
{:else if !error}
	<p class="sub">{t('common.loading')}</p>
{/if}

<style>
	.options {
		display: flex;
		flex-direction: column;
		gap: 10px;
		margin-bottom: 16px;
	}
	.options h2 {
		margin: 0;
		font-size: 16px;
	}
	.option {
		display: flex;
		gap: 10px;
		align-items: flex-start;
		cursor: pointer;
	}
	.option input {
		margin-top: 3px;
	}
	.option span {
		display: flex;
		flex-direction: column;
		gap: 2px;
	}
	.policy {
		display: flex;
		flex-wrap: wrap;
		gap: 8px 16px;
		margin: 8px 0 4px;
		font-size: 13px;
	}
	.policy label {
		display: flex;
		gap: 6px;
		align-items: center;
	}
	.small-btn {
		margin-inline-start: 6px;
		padding: 1px 8px;
		font-size: 12px;
	}
	.restart {
		color: var(--dup-strong);
	}
	section {
		margin-bottom: 20px;
	}
	.tiles {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(240px, 1fr));
		gap: 16px;
	}
	.tile {
		display: flex;
		flex-direction: column;
		gap: 2px;
	}
	.label,
	.muted {
		color: var(--muted);
	}
	.label {
		font-size: 13px;
	}
	.value {
		font-size: 22px;
		font-weight: 700;
	}
	.value.ok {
		color: var(--ok);
	}
	.value.warn {
		color: var(--accent);
	}
	.value.bad {
		color: var(--dup);
	}
	.hint,
	.small {
		color: var(--muted);
		font-size: 12.5px;
	}
	.update p {
		margin: 0 0 6px;
	}
	.update :global(.muted) {
		color: var(--muted);
	}
	.row {
		display: flex;
		flex-wrap: wrap;
		justify-content: space-between;
		gap: 16px;
	}
	.actions {
		display: flex;
		gap: 8px;
		align-items: flex-start;
		flex-wrap: wrap;
	}
	.actions.left {
		margin-top: 12px;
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
	.result {
		margin: 10px 0 0;
		padding: 8px 12px;
		border-radius: 8px;
		background: var(--surface-2);
	}
	.okline {
		color: var(--ok);
	}
	.badline {
		color: var(--dup);
	}
	.cols {
		display: grid;
		grid-template-columns: minmax(0, 1fr) minmax(0, 2fr);
		gap: 16px;
	}
	.versions,
	.events {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 6px;
	}
	.events li {
		display: grid;
		grid-template-columns: 90px 1fr;
		gap: 12px;
		font-size: 13px;
		padding-inline-start: 8px;
		border-inline-start: 3px solid var(--border);
	}
	.events li.warn {
		border-inline-start-color: var(--accent);
	}
	.events li.error {
		border-inline-start-color: var(--dup);
	}
	.events time {
		color: var(--muted);
		font-size: 12px;
	}
	.events span {
		overflow-wrap: anywhere;
	}
	@media (max-width: 760px) {
		.cols {
			grid-template-columns: 1fr;
		}
	}
</style>
