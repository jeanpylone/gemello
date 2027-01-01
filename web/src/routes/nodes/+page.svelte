<script lang="ts">
	import SourceForm from '#lib/components/SourceForm.svelte';
	import ShareCard from '#lib/components/ShareCard.svelte';
	import { api, type Asked, type Discovered, type NodesView } from '#lib/api.ts';
	import { ago, bytes, count } from '#lib/format.ts';
	import { t, th, type Key } from '#lib/i18n.svelte.ts';
	import en from '#lib/i18n/en.ts';

	let view = $state<NodesView | null>(null);
	let error = $state<string | null>(null);
	let line = $state('');
	let pairing = $state(false);
	let message = $state<string | null>(null);
	// Pairing codes typed for discovered agents, by device ID.
	let codes = $state<Record<string, string>>({});
	// Requests to discovered agents, by device ID.
	let asked = $state<Record<string, Asked>>({});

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

	/** Asks an agent to pair (`start`), or what became of the request. */
	async function ask(d: Discovered, start: boolean) {
		if (start) {
			pairing = true;
			message = null;
			error = null;
		}
		try {
			const a = await api.askNode(d, start);
			asked[d.device_id] = a;
			if (a.state === 'accepted') {
				message = t('nodes.paired', { name: a.name });
				delete asked[d.device_id];
				await refresh();
			}
		} catch (err) {
			error = (err as Error).message;
			delete asked[d.device_id];
		} finally {
			if (start) pairing = false;
		}
	}

	// Follows the requests waiting for an answer, one at a time each.
	const polling: Record<string, boolean> = {};
	$effect(() => {
		const timer = setInterval(async () => {
			for (const d of view?.discovered ?? []) {
				if (asked[d.device_id]?.state !== 'waiting' || polling[d.device_id]) continue;
				polling[d.device_id] = true;
				ask(d, false).finally(() => delete polling[d.device_id]);
			}
		}, 2000);
		return () => clearInterval(timer);
	});

	const pageOf = (d: Discovered, port: number) =>
		`http://${d.addr.slice(0, d.addr.lastIndexOf(':'))}:${port}/`;
	const hubId = $derived(view?.hub_device_id.split('-').slice(0, 4).join('-') ?? '');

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

	/** A place without Gemello: SFTP, WebDAV, S3. */
	/** Lets copies be removed from a place without Gemello: tried out first. */
	let allowing = $state<number | null>(null);
	async function allow(id: number, box: HTMLInputElement) {
		const yes = box.checked;
		allowing = id;
		error = '';
		try {
			await api.allowSource(id, yes);
			await refresh();
		} catch (e) {
			box.checked = !yes;
			error = (e as Error).message;
		}
		allowing = null;
	}
	const isSource = (n: { device_id: string }) => n.device_id.startsWith('source-');

	/** Pictures per second, one decimal. */
	const rate = (x: number) => (Math.round(x * 10) / 10).toLocaleString();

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
				{@const a = asked[d.device_id]}
				<form
					class="found-item"
					onsubmit={(e) => {
						if (a?.state === 'code') return pairFound(e, d);
						e.preventDefault();
						ask(d, true);
					}}
				>
					<div class="who">
						<span class="pulse" aria-hidden="true"></span>
						<div>
							<strong>{d.name}</strong>
							<p class="mono hint">{d.addr} · {d.device_id.slice(0, 9)}… · v{d.version}</p>
						</div>
					</div>
					{#if a?.state === 'code'}
						<input
							class="mono code"
							aria-label={t('nodes.code')}
							placeholder={t('nodes.code_placeholder')}
							bind:value={codes[d.device_id]}
							spellcheck="false"
							autocomplete="off"
						/>
					{/if}
					{#if a?.state === 'waiting' && !a.page_port}
						<span class="pulse" aria-hidden="true"></span>
					{:else if a?.state === 'waiting'}
						<a class="open" href={pageOf(d, a.page_port)} target="_blank" rel="noreferrer"
							>{t('nodes.open_page')}</a
						>
					{:else}
						<button
							class="primary"
							disabled={pairing || (a?.state === 'code' && !codeOk(codes[d.device_id]))}
							>{t('nodes.pair')}</button
						>
					{/if}
					{#if a}
						<p class="hint answer" role="status">
							{#if a.state === 'waiting'}
								{t('nodes.accept_on', { name: d.name })}
								<strong class="mono" dir="ltr">{hubId}</strong>
							{:else if a.state === 'code'}
								{t('nodes.needs_code')}
							{:else if a.state === 'refused'}
								{t('nodes.refused', { name: d.name })}
							{:else if a.state === 'expired'}
								{t('nodes.expired')}
							{/if}
						</p>
					{/if}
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

<SourceForm
	onadded={(name) => {
		message = t('nodes.source_added', { name });
		refresh();
	}}
/>

<ShareCard />

{#if message}<p class="ok-line">✓ {message}</p>{/if}
{#if error}<p class="error">{error}</p>{/if}

{#if view && view.nodes.length}
	<div class="list">
		{#each view.nodes as n (n.id)}
			<article class="card node">
				<div class="head">
					<div>
						<h2>{n.name}</h2>
						<p class="mono hint">
							{n.address}{#if !isSource(n)}
								· {n.device_id}{/if}
						</p>
					</div>
					<div class="actions">
						{#if !isSource(n)}
							<button disabled={!!n.activity} onclick={() => act(n.id, 'sync')}
								>{t('nodes.sync')}</button
							>
						{/if}
						<button disabled={!!n.activity} onclick={() => act(n.id, 'scan')}
							>{t('nodes.rescan')}</button
						>
						<button
							class="danger"
							disabled={!!n.activity && !isSource(n)}
							onclick={() => remove(n.id, n.name)}>{t('nodes.remove')}</button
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
							{n.activity.state === 'comparing'
								? n.activity.detail && t('nodes.left', { n: count(Number(n.activity.detail)) })
								: n.activity.detail}
						{:else}
							{t('nodes.last_sync', { ago: ago(n.last_sync) })}
						{/if}
					</span>
				</div>
				{#if n.last_error?.startsWith('connecting to ') && !n.activity}
					<p class="hint small" title={n.last_error}>{t('nodes.unreachable')}</p>
				{:else if n.last_error && !n.activity}
					<p class="error small">⚠ {n.last_error}</p>
				{/if}
				{#if isSource(n)}
					<div class="version hint">
						{#if n.writable === null}
							<span class="badge" title={t('nodes.source_intro')}>{t('nodes.actions_off')}</span>
						{:else}
							<label class="allow">
								<input
									type="checkbox"
									checked={n.writable}
									disabled={allowing === n.id}
									onchange={(e) => allow(n.id, e.currentTarget)}
								/>
								{t('nodes.source_allow')}
							</label>
							<span>{t('nodes.source_allow_hint')}</span>
						{/if}
					</div>
				{/if}
				{#if n.agent && view}
					<div class="version hint">
						<span>{t('nodes.agent_version', { v: n.agent.version })}</span>
						<span
							class={['badge', { on: n.agent.actions }]}
							title={n.agent.actions ? t('nodes.actions_on_hint') : t('nodes.actions_off_hint')}
							>{n.agent.actions ? t('nodes.actions_on') : t('nodes.actions_off')}</span
						>
						{#if n.agent.memory}
							<span
								>{t('nodes.memory', {
									now: bytes(n.agent.memory),
									peak: bytes(n.agent.memory_peak)
								})}</span
							>
						{/if}
						{#if n.speed && n.speed.pictures && n.speed.seconds > 0}
							<span>{t('nodes.speed', { n: rate(n.speed.pictures / n.speed.seconds) })}</span>
						{/if}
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
				{#if n.agent?.ffmpeg === 'limited' || n.agent?.ffmpeg === 'missing'}
					<p class="hint small">
						⚠ {t(`nodes.ffmpeg_${n.agent.ffmpeg}`, { name: n.name })}
						{t('nodes.ffmpeg_fix')}
					</p>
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
	.answer {
		flex-basis: 100%;
	}
	.open {
		font-weight: 600;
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
	.allow {
		display: flex;
		align-items: center;
		gap: 8px;
		color: var(--text);
	}
	.allow input {
		width: auto;
		margin: 0;
	}
</style>
