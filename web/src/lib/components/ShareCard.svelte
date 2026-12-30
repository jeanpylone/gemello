<script lang="ts">
	// Machines that see this one's files, and the name they show it under.
	import { api, type Machine, type ShareView } from '#lib/api.ts';
	import { t } from '#lib/i18n.svelte.ts';

	let view = $state<ShareView | null>(null);
	let name = $state('');
	let error = $state<string | null>(null);

	async function refresh() {
		try {
			const s = await api.share();
			// Not while a new name is being typed.
			if (!view || name === view.name) name = s.name;
			view = s;
		} catch {
			// Restarting: asked again later.
		}
	}
	$effect(() => {
		refresh();
		const timer = setInterval(refresh, 4000);
		return () => clearInterval(timer);
	});

	async function act(f: () => Promise<unknown>) {
		error = null;
		try {
			await f();
			await refresh();
		} catch (e) {
			error = (e as Error).message;
		}
	}
	function rename(e: SubmitEvent) {
		e.preventDefault();
		act(() => api.setShare({ name }));
	}
	async function set(c: { on?: boolean; changes?: boolean; decisions?: boolean }) {
		await act(() => api.setShare(c));
		if (c.on) window.dispatchEvent(new Event('gemello:share'));
	}
	function unpair(m: Machine) {
		if (confirm(t('share.confirm', { name: m.name }))) act(() => api.unpairShare(m.id));
	}
</script>

{#if view}
	<section class="card">
		<h2>{t('share.title')}</h2>
		{#if !view.forced}
			<label class="switch">
				<input
					type="checkbox"
					checked={view.state !== 'off'}
					onchange={(e) => set({ on: e.currentTarget.checked })}
				/>
				<span>
					<b>{t('share.on')}</b>
					<small class="hint">{t('share.on_hint', { port: String(view.port) })}</small>
				</span>
			</label>
		{/if}
		{#if view.state === 'starting'}
			<p class="hint" role="status">{t('share.starting')}</p>
		{:else if view.state === 'failed'}
			<p class="error">⚠ {t('share.error', { msg: view.error ?? '' })}</p>
		{:else if view.state === 'on'}
			<label class="switch">
				<input
					type="checkbox"
					checked={view.changes}
					onchange={(e) => set({ changes: e.currentTarget.checked })}
				/>
				<span>
					<b>{t('share.changes')}</b>
					<small class="hint">{t('share.changes_hint')}</small>
				</span>
			</label>
			{#if view.machines.length}
				<p class="hint">{t('share.intro')}</p>
				<ul>
					{#each view.machines as m (m.id)}
						<li>
							<div>
								<strong>{m.name}</strong>
								<span class="mono hint" dir="ltr">{m.id.split('-').slice(0, 4).join('-')}</span>
							</div>
							<button onclick={() => unpair(m)}>{t('share.remove')}</button>
						</li>
					{/each}
				</ul>
			{:else}
				<p>{t('share.none')}</p>
				<p class="hint">{t('share.firewall', { port: String(view.port) })}</p>
			{/if}
			<form onsubmit={rename}>
				<label>{t('share.name')} <input bind:value={name} maxlength="40" /></label>
				<button disabled={!name.trim() || name.trim() === view.name}>{t('common.save')}</button>
			</form>
		{/if}
		<label class="switch">
			<input
				type="checkbox"
				checked={view.decisions}
				onchange={(e) => set({ decisions: e.currentTarget.checked })}
			/>
			<span>
				<b>{t('share.decisions')}</b>
				<small class="hint">{t('share.decisions_hint')}</small>
			</span>
		</label>
		{#if error}<p class="error">{error}</p>{/if}
	</section>
{/if}

<style>
	section {
		margin-bottom: 20px;
	}
	h2 {
		margin-top: 0;
	}
	.hint {
		color: var(--muted);
		font-size: 12.5px;
	}
	ul {
		list-style: none;
		margin: 12px 0;
		padding: 0;
	}
	li {
		display: flex;
		justify-content: space-between;
		align-items: center;
		gap: 12px;
		padding: 8px 0;
		border-top: 1px solid var(--border);
	}
	.switch {
		display: flex;
		gap: 10px;
		align-items: flex-start;
		margin: 12px 0;
	}
	.switch small {
		display: block;
	}
	form {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
		margin-top: 12px;
	}
	form input {
		margin-inline-start: 8px;
		width: 14em;
	}
</style>
