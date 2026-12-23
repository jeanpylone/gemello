<script lang="ts">
	import { api, type NodesView } from '#lib/api.ts';
	import { ago, bytes } from '#lib/format.ts';
	import { t, th, type Key } from '#lib/i18n.svelte.ts';
	import en from '#lib/i18n/en.ts';

	let view = $state<NodesView | null>(null);
	let error = $state<string | null>(null);
	let line = $state('');
	let pairing = $state(false);
	let message = $state<string | null>(null);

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

	async function pair(e: SubmitEvent) {
		e.preventDefault();
		pairing = true;
		message = null;
		error = null;
		try {
			const n = await api.pairNode(line);
			message = t('nodes.paired', { name: n.name });
			line = '';
			await refresh();
		} catch (err) {
			error = (err as Error).message;
		} finally {
			pairing = false;
		}
	}

	async function act(id: number, action: 'sync' | 'scan') {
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
			</article>
		{/each}
	</div>
{:else if view}
	<p class="card empty">{t('nodes.none')}</p>
{/if}

<style>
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
</style>
