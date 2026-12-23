<script lang="ts">
	import { api, type SystemAction, type SystemStatus } from '#lib/api.ts';
	import { ago, bytes, duration, time } from '#lib/format.ts';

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

	const STATE_LABEL: Record<string, string> = {
		starting: 'Starting',
		running: 'Running',
		probation: 'Testing new version',
		restarting: 'Restarting',
		degraded: 'Degraded',
		updating: 'Updating',
		stopping: 'Stopping'
	};
	const now = () => Date.now() / 1000;
</script>

<svelte:head><title>System · Gemello</title></svelte:head>

<h1>System</h1>
<p class="sub">Health of the Gemello service and its updates.</p>

{#if error}<p class="error">{error}</p>{/if}

{#if status && !status.supervised}
	<div class="card">
		<h2>Not supervised</h2>
		<p>
			This hub (v{status.version}) runs without <code class="mono">gemello daemon</code>: no
			automatic restart, health monitoring or updates.
		</p>
		<p class="muted">
			Start it with <code class="mono">gemello daemon --source /path/to/releases</code> instead of
			<code class="mono">gemello serve</code>.
		</p>
	</div>
{:else if sup}
	<section class="tiles">
		<div class="card tile">
			<span class="label">Service</span>
			<span
				class={[
					'value',
					{
						ok: sup.state === 'running' && sup.worker?.healthy,
						warn: ['probation', 'updating', 'starting'].includes(sup.state),
						bad: ['degraded', 'restarting'].includes(sup.state)
					}
				]}>{STATE_LABEL[sup.state] ?? sup.state}</span
			>
			<span class="hint">
				{#if sup.worker}
					v{sup.worker.version} · up {duration(now() - sup.worker.started_at)} · pid {sup.worker
						.pid}
				{:else}
					worker not running{sup.last_exit ? ` — ${sup.last_exit}` : ''}
				{/if}
			</span>
		</div>
		<div class="card tile">
			<span class="label">Health</span>
			<span class={['value', { ok: sup.worker?.healthy, bad: sup.worker && !sup.worker.healthy }]}>
				{sup.worker?.healthy ? 'Healthy' : 'Not responding'}
			</span>
			<span class="hint">
				{sup.worker?.last_health_ok
					? `last check ${ago(sup.worker.last_health_ok)}`
					: 'no answer yet'}
				· {sup.restarts} restart{sup.restarts === 1 ? '' : 's'}
				{#if sup.worker?.rss_bytes}· {bytes(sup.worker.rss_bytes)} RAM{/if}
			</span>
		</div>
		<div class="card tile">
			<span class="label">Index</span>
			<span class={['value', { ok: sup.integrity?.ok, bad: sup.integrity && !sup.integrity.ok }]}>
				{sup.index_bytes !== null ? bytes(sup.index_bytes) : '—'}
			</span>
			<span class="hint">
				{sup.disk_free_bytes !== null ? `${bytes(sup.disk_free_bytes)} free` : ''}
				· integrity {sup.integrity
					? sup.integrity.ok
						? `ok ${ago(sup.integrity.at)}`
						: sup.integrity.message
					: 'not checked yet'}
			</span>
		</div>
	</section>

	<section class="card update">
		<div class="row">
			<div>
				<h2>Updates</h2>
				{#if sup.policy === 'off'}
					<p class="muted">Disabled (<code class="mono">--no-update</code>).</p>
				{:else if sup.available}
					<p>
						<strong>Version {sup.available.version}</strong> is available
						<span class="muted"
							>(released {ago(sup.available.released)}, {sup.available.source})</span
						>.
					</p>
					{#if sup.available.schema_change}
						<p class="muted">
							It upgrades the index format: the index is backed up first and restored if the new
							version fails.
						</p>
					{/if}
				{:else}
					<p>
						Up to date (v{sup.current}).
						<span class="muted">Last check {ago(sup.last_check)}.</span>
					</p>
				{/if}
				<p class="muted small">
					Mode: <strong
						>{sup.policy === 'auto'
							? 'automatic'
							: sup.policy === 'notify'
								? 'ask before installing'
								: 'off'}</strong
					>. Releases are verified (Ed25519 signature, SHA-256), tested for 60 s and rolled back
					automatically if unhealthy.
					{#if sup.sources.length === 0}No update source configured (<code class="mono"
							>--source</code
						>).{/if}
				</p>
			</div>
			<div class="actions">
				{#if sup.available}
					<button
						class="primary"
						disabled={pending !== null || sup.state === 'probation' || sup.state === 'updating'}
						onclick={() => act('install', sup.available?.version)}
					>
						{pending === 'install' ? 'Installing…' : `Install ${sup.available.version}`}
					</button>
				{/if}
				{#if sup.policy !== 'off'}
					<button disabled={pending !== null} onclick={() => act('check')}>
						{pending === 'check' ? 'Checking…' : 'Check now'}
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
			<h2>Versions</h2>
			<ul class="versions">
				{#each [...sup.installed].reverse() as v (v)}
					<li class="mono">
						{v}
						{#if v === sup.current}<span class="badge acc">current</span>{/if}
						{#if v === sup.previous}<span class="badge">previous</span>{/if}
						{#if v === sup.daemon_version}<span class="badge">bootstrap</span>{/if}
					</li>
				{/each}
				{#each sup.bad as v (v)}
					<li class="mono muted">{v} <span class="badge dup">failed, blocked</span></li>
				{/each}
			</ul>
			<div class="actions left">
				<button disabled={pending !== null} onclick={() => act('restart')}>Restart service</button>
				{#if sup.previous}
					<button disabled={pending !== null} onclick={() => act('rollback')}>
						Roll back to {sup.previous}
					</button>
				{/if}
			</div>
		</div>
		<div class="card">
			<h2>Events</h2>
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
	<p class="sub">Loading…</p>
{/if}

<style>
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
		padding-left: 8px;
		border-left: 3px solid var(--border);
	}
	.events li.warn {
		border-left-color: var(--accent);
	}
	.events li.error {
		border-left-color: var(--dup);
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
