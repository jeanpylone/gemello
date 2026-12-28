<script lang="ts">
	import { api, type Discovered, type NodesView } from '#lib/api.ts';
	import { ago, bytes } from '#lib/format.ts';
	import { t, th, type Key } from '#lib/i18n.svelte.ts';
	import en from '#lib/i18n/en.ts';

	let view = $state<NodesView | null>(null);
	let error = $state<string | null>(null);
	let line = $state('');
	let pairing = $state(false);
	let message = $state<string | null>(null);
	// Pairing codes typed for discovered agents, by device ID.
	let codes = $state<Record<string, string>>({});

	async function refresh() {
		try {
			view = await api.nodes();
			error = null;
		} catch (e) {
			error = (e as Error).message;
		}
	}

	$effect(() => {
		refresh();
		const t = setInterval(refresh, 2000);
		return () => clearInterval(t);
	});

	async function pairWith(pairingLine: string): Promise<boolean> {
		pairing = true;
		message = null;
		error = null;
		try {
			const n = await api.pairNode(pairingLine);
			message = t('nodes.paired', { name: n.name });
			await refresh();
			return true;
		} catch (err) {
			error = (err as Error).message;
			return false;
		} finally {
			pairing = false;
		}
	}

	async function pair(e: SubmitEvent) {
		e.preventDefault();
		if (await pairWith(line)) line = '';
	}

	// A discovered agent: its address and device ID come from the network,
	// only the secret code is typed.
	async function pairFound(e: SubmitEvent, d: Discovered) {
		e.preventDefault();
		const code = (codes[d.device_id] ?? '').trim();
		const ok = await pairWith(
			`gemello://${d.addr}?id=${d.device_id}&token=${encodeURIComponent(code)}`
		);
		if (ok) delete codes[d.device_id];
	}
	const codeOk = (c: string | undefined) => (c ?? '').replace(/[^a-z0-9]/gi, '').length >= 16;

	/** `a` older than `b` (x.y.z). */
	function older(a: string, b: string): boolean {
		const p = (v: string) => v.split(/[.-]/).map((x) => parseInt(x, 10) || 0);
		const [x, y] = [p(a), p(b)];
		for (let i = 0; i < 3; i++) if ((x[i] ?? 0) !== (y[i] ?? 0)) return (x[i] ?? 0) < (y[i] ?? 0);
		return false;
	}

	async function act(id: number, action: 'sync' | 'scan' | 'update') {
		try {
			await api.nodeAction(id, action);
			await refresh();
		} catch (e) {
			error = (e as Error).message;
		}
	}

	async function remove(id: number, name: string) {
		if (!confirm(t('nodes.confirm_remove', { name }))) return;
		try {
			await api.removeNode(id);
			await refresh();
		} catch (e) {
			error = (e as Error).message;
		}
	}

	function stateLabel(s: string): string {
		const k = `nodes.state.${s}`;
		return k in en ? t(k as Key) : s;
	}
</script>

<svelte:head><title>{t('nodes.title')} · Gemello</title></svelte:head>

<h1>{t('nodes.title')}</h1>
<p class="sub">{@html th('nodes.intro', { cmd: 'gemello agent' })}</p>

{#if view?.discovered.length}
	<section class="card found">
		<h2>{t('nodes.found')}</h2>
		<p class="hint">{@html th('nodes.found_intro')}</p>
		<div class="found-list">
			{#each view.discovered as d (d.device_id)}
				<form class="found-item" onsubmit={(e) => pairFound(e, d)}>
					<div class="who">
						<span class="pulse" aria-hidden="true"></span>
						<div>
							<strong>{d.name}</strong>
							<p class="mono hint">{d.addr} · {d.device_id.slice(0, 9)}… · v{d.version}</p>
						</div>
					</div>
					<input
						class="mono code"
						aria-label={t('nodes.code')}
						placeholder={t('nodes.code_placeholder')}
						bind:value={codes[d.device_id]}
						spellcheck="false"
						autocomplete="off"
					/>
					<button class="primary" disabled={pairing || !codeOk(codes[d.device_id])}
						>{t('nodes.pair')}</button
					>
				</form>
			{/each}
		</div>
	</section>
{/if}

<section class="cols">
	<form class="card" onsubmit={pair}>
		<h2>{t('nodes.add')}</h2>
		<ol class="steps">
			<li>
				{@html th('nodes.step_run', {
					cmd: 'gemello agent --root /share/Photos --root /share/Public'
				})}
			</li>
			<li>{@html th('nodes.step_paste', { prefix: 'gemello://…' })}</li>
		</ol>
		<input
			class="mono"
			bind:value={line}
			placeholder="gemello://192.168.1.20:7461?id=XXXX-…&token=…"
			spellcheck="false"
			autocomplete="off"
		/>
		<div class="row">
			<button class="primary" disabled={pairing || !line.trim().startsWith('gemello://')}>
				{pairing ? t('nodes.pairing') : t('nodes.pair')}
			</button>
			<span class="hint">{t('nodes.encrypted')}</span>
		</div>
	</form>

	<div class="card me">
		<h2>{t('nodes.hub')}</h2>
		<p class="hint">{t('nodes.device_id')}</p>
		<p class="mono id">{view?.hub_device_id ?? '…'}</p>
		<p class="hint">{t('nodes.hub_hint')}</p>
	</div>
</section>

{#if message}<p class="ok-line">✓ {message}</p>{/if}
{#if error}<p class="error">{error}</p>{/if}

{#if view && view.nodes.length}
	<div class="list">
		{#each view.nodes as n (n.id)}
			<article class="card node">
				<div class="head">
					<div>
						<h2>{n.name}</h2>
						<p class="mono hint">{n.address} · {n.device_id}</p>
					</div>
					<div class="actions">
						<button disabled={!!n.activity} onclick={() => act(n.id, 'sync')}
							>{t('nodes.sync')}</button
						>
						<button disabled={!!n.activity} onclick={() => act(n.id, 'scan')}
							>{t('nodes.rescan')}</button
						>
						<button class="danger" disabled={!!n.activity} onclick={() => remove(n.id, n.name)}
							>{t('nodes.remove')}</button
						>
					</div>
				</div>
				<div class="figures num">
					<span>{@html th('nodes.volumes', { n: n.volumes })}</span>
					<span>{@html th('nodes.files', { n: n.files })}</span>
					<span><strong>{bytes(n.bytes)}</strong></span>
					<span class="hint">
						{#if n.activity}
							<span class="badge acc">{stateLabel(n.activity.state)}…</span>
							{n.activity.detail}
						{:else}
							{t('nodes.last_sync', { ago: ago(n.last_sync) })}
						{/if}
					</span>
				</div>
				{#if n.last_error && !n.activity}<p class="error small">⚠ {n.last_error}</p>{/if}
				{#if n.agent && view}
					<div class="version hint">
						<span>{t('nodes.agent_version', { v: n.agent.version })}</span>
						<span
							class={['badge', { on: n.agent.actions }]}
							title={n.agent.actions ? t('nodes.actions_on_hint') : t('nodes.actions_off_hint')}
							>{n.agent.actions ? t('nodes.actions_on') : t('nodes.actions_off')}</span
						>
						{#if older(n.agent.version, view.hub_version) && n.agent.target && n.agent.supervised}
							<button disabled={!!n.activity} onclick={() => act(n.id, 'update')}
								>{t('nodes.update')}</button
							>
						{:else if older(n.agent.version, view.hub_version) && !n.agent.target}
							<span>{t('nodes.update_by_hand', { hub: view.hub_version })}</span>
						{:else if older(n.agent.version, view.hub_version)}
							<span>{t('nodes.update_unsupervised', { hub: view.hub_version })}</span>
						{/if}
					</div>
				{/if}
				{#if n.update && !n.activity}
					{#if n.update.ok}
						<p class="ok small">✓ {t('nodes.update_sent', { v: n.update.message })}</p>
					{:else}
						<p class="error small">⚠ {t('nodes.update_failed', { msg: n.update.message })}</p>
					{/if}
				{/if}
			</article>
		{/each}
	</div>
{:else if view}
	<p class="card empty">{t('nodes.none')}</p>
{/if}

<style>
	.badge {
		padding: 1px 8px;
		border-radius: 10px;
		background: var(--surface-2);
		font-size: 11px;
	}
	.badge.on {
		background: var(--accent-soft);
		color: var(--accent);
	}
	.found {
		margin-bottom: 16px;
		border-color: var(--accent);
	}
	.found h2 {
		margin-top: 0;
	}
	.found-list {
		display: grid;
		gap: 10px;
		margin-top: 12px;
	}
	.found-item {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 12px;
	}
	.who {
		display: flex;
		align-items: center;
		gap: 10px;
		flex: 1 1 260px;
		min-width: 0;
	}
	.who p {
		margin: 2px 0 0;
		overflow-wrap: anywhere;
	}
	.code {
		width: 210px;
		text-transform: uppercase;
	}
	.pulse {
		width: 10px;
		height: 10px;
		border-radius: 50%;
		background: var(--ok);
		flex: none;
		animation: pulse 2s infinite;
	}
	@keyframes pulse {
		0% {
			box-shadow: 0 0 0 0 color-mix(in srgb, var(--ok) 60%, transparent);
		}
		70% {
			box-shadow: 0 0 0 8px transparent;
		}
		100% {
			box-shadow: 0 0 0 0 transparent;
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.pulse {
			animation: none;
		}
	}
	.cols {
		display: grid;
		grid-template-columns: minmax(0, 2fr) minmax(0, 1fr);
		gap: 16px;
		margin-bottom: 20px;
	}
	.steps {
		margin: 0 0 12px;
		padding-inline-start: 20px;
		color: var(--muted);
		display: grid;
		gap: 6px;
	}
	input {
		width: 100%;
		font-size: 12.5px;
	}
	.row {
		display: flex;
		align-items: center;
		gap: 12px;
		margin-top: 12px;
		flex-wrap: wrap;
	}
	.hint {
		color: var(--muted);
		font-size: 12.5px;
		margin: 0;
	}
	.me .id {
		margin: 4px 0 12px;
		font-weight: 600;
		overflow-wrap: anywhere;
	}
	button.primary {
		background: var(--accent);
		border-color: var(--accent);
		color: #fff;
		font-weight: 600;
	}
	button.danger {
		color: var(--dup);
	}
	button:disabled {
		opacity: 0.5;
		cursor: default;
	}
	.ok-line {
		color: var(--ok);
	}
	.list {
		display: grid;
		gap: 12px;
	}
	.head {
		display: flex;
		justify-content: space-between;
		gap: 12px;
		flex-wrap: wrap;
	}
	.head h2 {
		margin: 0;
	}
	.head p {
		overflow-wrap: anywhere;
	}
	.actions {
		display: flex;
		gap: 8px;
		align-items: flex-start;
	}
	.figures {
		display: flex;
		flex-wrap: wrap;
		gap: 8px 24px;
		margin-top: 12px;
		align-items: center;
	}
	.small {
		font-size: 12.5px;
		margin: 8px 0 0;
	}
	@media (max-width: 760px) {
		.cols {
			grid-template-columns: 1fr;
		}
	}
	.version {
		display: flex;
		gap: 0.75rem;
		align-items: center;
		flex-wrap: wrap;
		margin-top: 0.5rem;
	}
	.ok {
		color: var(--ok, #1a7f37);
	}
</style>
