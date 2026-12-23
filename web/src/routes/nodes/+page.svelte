<script lang="ts">
	import { api, type NodesView } from '#lib/api.ts';
	import { ago, bytes, count } from '#lib/format.ts';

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
			message = `Paired with ${n.name}. Its index is being synchronised.`;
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
		if (!confirm(`Forget ${name} and everything indexed from it? Its files are not touched.`))
			return;
		try {
			await api.removeNode(id);
			await refresh();
		} catch (e) {
			error = (e as Error).message;
		}
	}
</script>

<svelte:head><title>Nodes · Gemello</title></svelte:head>

<h1>Nodes</h1>
<p class="sub">
	Other machines (a NAS, another computer) run <code class="mono">gemello agent</code>: they index
	their own disks and send only metadata and digests here, never file contents.
</p>

<section class="cols">
	<form class="card" onsubmit={pair}>
		<h2>Add a node</h2>
		<ol class="steps">
			<li>
				On the other machine, run
				<code class="mono">gemello agent --root /share/Photos --root /share/Public</code>
				(or the <em>agent</em> Docker image on a NAS).
			</li>
			<li>Copy the <code class="mono">gemello://…</code> line it prints and paste it here.</li>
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
				{pairing ? 'Pairing…' : 'Pair'}
			</button>
			<span class="hint"
				>The connection is encrypted and both machines are authenticated by their device ID.</span
			>
		</div>
	</form>

	<div class="card me">
		<h2>This hub</h2>
		<p class="hint">Device ID</p>
		<p class="mono id">{view?.hub_device_id ?? '…'}</p>
		<p class="hint">
			Agents only answer hubs that paired with their token. Nodes are synchronised every 15 minutes.
		</p>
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
						<button disabled={!!n.activity} onclick={() => act(n.id, 'sync')}>Sync</button>
						<button disabled={!!n.activity} onclick={() => act(n.id, 'scan')}>Rescan</button>
						<button class="danger" disabled={!!n.activity} onclick={() => remove(n.id, n.name)}
							>Remove</button
						>
					</div>
				</div>
				<div class="figures num">
					<span><strong>{count(n.volumes)}</strong> volumes</span>
					<span><strong>{count(n.files)}</strong> files</span>
					<span><strong>{bytes(n.bytes)}</strong></span>
					<span class="hint">
						{#if n.activity}
							<span class="badge acc">{n.activity.state}…</span>
							{n.activity.detail}
						{:else}
							last sync {ago(n.last_sync)}
						{/if}
					</span>
				</div>
				{#if n.last_error && !n.activity}<p class="error small">⚠ {n.last_error}</p>{/if}
			</article>
		{/each}
	</div>
{:else if view}
	<p class="card empty">No node yet.</p>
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
		padding-left: 20px;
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
