<script lang="ts">
	import { api, type DeletedView } from '#lib/api.ts';
	import { toast } from '#lib/cart.svelte.ts';
	import { bytes } from '#lib/format.ts';
	import { locale, t } from '#lib/i18n.svelte.ts';
	import PathLabel from '#lib/components/PathLabel.svelte';

	let view = $state<DeletedView | null>(null);
	async function load() {
		try {
			view = await api.deleted();
		} catch (e) {
			toast((e as Error).message, true);
		}
	}
	$effect(() => void load());
	const day = (s: number) =>
		new Date(s * 1000).toLocaleDateString(locale(), { dateStyle: 'medium' });
	async function forget(hash: string) {
		try {
			await api.forgetDeleted(hash);
			toast(t('deleted.forgotten'));
			await load();
		} catch (e) {
			toast((e as Error).message, true);
		}
	}
</script>

<svelte:head><title>{t('deleted.title')} · Gemello</title></svelte:head>

<h1>{t('deleted.title')}</h1>
<p class="sub">{t('deleted.intro')}</p>

{#if view}
	<section class="card">
		<h2>{t('deleted.back', { n: view.back.length })}</h2>
		{#if view.back.length === 0}
			<p class="muted">{t('deleted.none_back')}</p>
		{:else}
			<p>
				{t('deleted.back_hint', { size: bytes(view.back_bytes) })}
				<a href="/triage?which=deleted">{t('deleted.review')}</a>
			</p>
			<ul>
				{#each view.back as b (b.entry_id)}
					<li>
						<PathLabel path={b.path} online={b.online || b.remote} />
						<small class="muted">
							· {bytes(b.size)} · {t('deleted.when', { date: day(b.deleted) })}</small
						>
					</li>
				{/each}
			</ul>
		{/if}
	</section>

	<section class="card">
		<h2>{t('deleted.remembered', { n: view.total })}</h2>
		{#if view.total === 0}
			<p class="muted">{t('deleted.empty')}</p>
		{:else}
			<table>
				<thead>
					<tr>
						<th>{t('deleted.name')}</th>
						<th class="num">{t('deleted.size')}</th>
						<th>{t('deleted.date')}</th>
						<th class="num">{t('deleted.copies')}</th>
						<th></th>
					</tr>
				</thead>
				<tbody>
					{#each view.remembered as r (r.hash)}
						<tr>
							<td title={r.hash}>{r.name}</td>
							<td class="num">{bytes(r.size)}</td>
							<td>{day(r.added)}</td>
							<td class={['num', r.copies > 0 && 'back']}>{r.copies}</td>
							<td
								><button class="link" onclick={() => forget(r.hash)}>{t('deleted.forget')}</button
								></td
							>
						</tr>
					{/each}
				</tbody>
			</table>
		{/if}
	</section>
{/if}

<style>
	.sub,
	.muted {
		color: var(--muted);
	}
	section {
		margin-bottom: 16px;
	}
	h2 {
		font-size: 16px;
		margin: 0 0 8px;
	}
	ul {
		margin: 0;
		padding-inline-start: 18px;
		font-size: 13px;
	}
	table {
		width: 100%;
		border-collapse: collapse;
		font-size: 13px;
	}
	th,
	td {
		text-align: start;
		padding: 5px 8px;
		border-bottom: 1px solid var(--border);
	}
	.num {
		text-align: end;
	}
	.back {
		color: #c92a2a;
		font-weight: 600;
	}
</style>
