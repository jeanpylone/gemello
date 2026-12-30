<script lang="ts">
	// Machines asking to see this one's files: answered from any page.
	import { api, type Machine } from '#lib/api.ts';
	import { t } from '#lib/i18n.svelte.ts';

	let asking = $state<Machine[]>([]);
	let error = $state<string | null>(null);

	$effect(() => {
		let timer: ReturnType<typeof setTimeout> | undefined;
		let stopped = false;
		const poll = async () => {
			clearTimeout(timer);
			let on = true;
			try {
				const s = await api.share();
				asking = s.asking;
				on = s.state !== 'off';
			} catch {
				// Restarting, or signed out: asked again later.
			}
			if (!stopped) timer = setTimeout(poll, on ? 4000 : 20_000);
		};
		poll();
		// Just turned on, in the Nodes page.
		window.addEventListener('gemello:share', poll);
		return () => {
			stopped = true;
			window.removeEventListener('gemello:share', poll);
			clearTimeout(timer);
		};
	});

	async function answer(m: Machine, accept: boolean) {
		error = null;
		try {
			await api.answerShare(m.id, accept);
			asking = asking.filter((a) => a.id !== m.id);
		} catch (e) {
			error = (e as Error).message;
		}
	}
	const code = (id: string) => id.split('-').slice(0, 4).join('-');
</script>

{#each asking as m (m.id)}
	<section class="card ask" role="alert">
		<div>
			<strong>{t('share.asks', { name: m.name, from: m.from ?? '' })}</strong>
			<p>{t('share.check')} <strong class="mono" dir="ltr">{code(m.id)}</strong></p>
		</div>
		<div class="actions">
			<button class="primary" onclick={() => answer(m, true)}>{t('share.accept')}</button>
			<button onclick={() => answer(m, false)}>{t('share.refuse')}</button>
		</div>
	</section>
{/each}
{#if error}<p class="error">{error}</p>{/if}

<style>
	.ask {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: 12px;
		margin-bottom: 20px;
		border-color: var(--accent);
	}
	p {
		margin: 4px 0 0;
		color: var(--muted);
	}
	.actions {
		display: flex;
		gap: 8px;
	}
	.primary {
		background: var(--accent);
		border-color: var(--accent);
		color: #fff;
		font-weight: 600;
	}
</style>
