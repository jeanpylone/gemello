<script lang="ts">
	import { api, type DeletedView } from '#lib/api.ts';
	import { toast } from '#lib/cart.svelte.ts';
	import { bytes } from '#lib/format.ts';
	import { locale, t } from '#lib/i18n.svelte.ts';
	import BigList from './BigList.svelte';

	/** Contents deleted on purpose: copies found again, and what is remembered. */
	let view = $state<DeletedView | null>(null);
	async function load() {
		view = await api.deleted();
		return view;
	}
	const day = (s: number) =>
		new Date(s * 1000).toLocaleDateString(locale(), { dateStyle: 'medium' });
	let list = $state<{ reload: () => Promise<void> } | null>(null);
	async function forget(hash: string) {
		try {
			await api.forgetDeleted(hash);
			toast(t('deleted.forgotten'));
			await list?.reload();
		} catch (e) {
			toast((e as Error).message, true);
		}
	}
</script>

<BigList mode="deleted" bind:this={list} deleted={load} />

{#if view}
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
	.muted {
		color: var(--muted);
	}
	section {
		margin-top: 20px;
	}
	h2 {
		font-size: 16px;
		margin: 0 0 8px;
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
