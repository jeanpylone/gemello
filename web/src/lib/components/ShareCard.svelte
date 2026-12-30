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
		act(() => api.renameShare(name));
	}
	function unpair(m: Machine) {
		if (confirm(t('share.confirm', { name: m.name }))) act(() => api.unpairShare(m.id));
	}
</script>

{#if view?.error}
	<p class="error">⚠ {t('share.error', { msg: view.error })}</p>
{:else if view?.on}
	<section class="card">
		<h2>{t('share.title')}</h2>
		<p class="hint">{t('share.intro')}</p>
		{#if view.machines.length}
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
		{/if}
		<form onsubmit={rename}>
			<label>{t('share.name')} <input bind:value={name} maxlength="40" /></label>
			<button disabled={!name.trim() || name.trim() === view.name}>{t('common.save')}</button>
		</form>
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
	form {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
		margin-top: 12px;
	}
	input {
		margin-inline-start: 8px;
		width: 14em;
	}
</style>
