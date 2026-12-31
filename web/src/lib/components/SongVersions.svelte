<script lang="ts">
	import { api, type Song, type SongList } from '#lib/api.ts';
	import { cart, toast } from '#lib/cart.svelte.ts';
	import { bytes, count } from '#lib/format.ts';
	import { t } from '#lib/i18n.svelte.ts';
	import PathLabel from './PathLabel.svelte';

	/** Songs kept in several qualities: the best is proposed, the others go. */
	let list = $state<SongList | null>(null);
	api.songVersions().then((l) => (list = l));

	/** The version to keep of each song; the best (first) by default. */
	let chosen = $state<Record<number, number>>({});
	const kept = (s: Song) => chosen[s.versions[0].entries[0]] ?? 0;
	const others = (s: Song) => s.versions.filter((_, i) => i !== kept(s)).flatMap((v) => v.entries);
	const taken = (s: Song) => cart.has(s.versions.flatMap((v) => v.entries));
	const addition = (s: Song) => ({
		kind: 'versions' as const,
		keep: s.versions[kept(s)].entries[0],
		remove: others(s)
	});
	const left = $derived((list?.songs ?? []).filter((s) => !taken(s)));

	let busy = $state(false);
	async function all() {
		busy = true;
		let [n, freed] = [0, 0];
		try {
			for (const s of left) {
				const r = await api.cartAdd(addition(s));
				if (r.added) {
					n++;
					freed += r.bytes;
				}
			}
			toast(t('library.songs_added', { n, size: bytes(freed) }));
		} catch (e) {
			toast((e as Error).message, true);
		}
		await cart.refresh();
		busy = false;
	}
</script>

{#if !list}
	<p class="muted">{t('common.loading')}</p>
{:else if list.total === 0}
	<p class="muted">{t('library.songs_none')}</p>
{:else}
	<div class="top">
		<p>{t('library.songs_intro', { n: list.total, size: bytes(list.bytes) })}</p>
		{#if left.length > 1}
			<button class="primary" disabled={busy} onclick={all}
				>{t('library.songs_all', { n: left.length })}</button
			>
		{/if}
	</div>
	<ul>
		{#each list.songs as s (s.versions[0].entries[0])}
			{@const inCart = taken(s)}
			<li class={['card', { done: inCart }]}>
				<div class="head">
					<span><b>{s.title}</b> <span class="muted">{s.artist}</span></span>
					{#if inCart}<span class="muted">{t('big.in_cart')}</span>
					{:else}<button disabled={busy} onclick={() => cart.add(addition(s))}
							>{t('library.songs_keep')}</button
						>{/if}
				</div>
				{#each s.versions as v, i (v.entries[0])}
					<label>
						<input
							type="radio"
							name="v{s.versions[0].entries[0]}"
							checked={kept(s) === i}
							disabled={inCart}
							onchange={() => (chosen[s.versions[0].entries[0]] = i)}
						/>
						<span class={['q', { best: v.lossless }]}
							>{v.format}{v.lossless ? '' : ` ${count(v.kbps)} kb/s`}</span
						>
						<span class="path"><PathLabel path={v.path} online reveal={false} /></span>
						{#if v.entries.length > 1}<span class="muted">×{v.entries.length}</span>{/if}
						<span class="muted size">{bytes(v.size)}</span>
					</label>
				{/each}
			</li>
		{/each}
	</ul>
	{#if list.total > list.songs.length}
		<p class="muted">{t('library.songs_more', { n: list.total - list.songs.length })}</p>
	{/if}
{/if}

<style>
	.muted {
		color: var(--muted);
	}
	.top {
		display: flex;
		flex-wrap: wrap;
		gap: 12px;
		align-items: center;
		justify-content: space-between;
		margin-bottom: 12px;
	}
	.top p {
		margin: 0;
	}
	.primary {
		background: var(--accent);
		border-color: var(--accent);
		color: #fff;
	}
	ul {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 10px;
	}
	li {
		padding: 10px 14px;
	}
	.done {
		opacity: 0.55;
	}
	.head {
		display: flex;
		justify-content: space-between;
		align-items: center;
		gap: 12px;
		margin-bottom: 4px;
	}
	label {
		display: flex;
		gap: 10px;
		align-items: center;
		padding: 4px 0;
		font-size: 13px;
	}
	.q {
		flex: none;
		min-width: 92px;
		padding: 1px 8px;
		border-radius: 6px;
		background: var(--surface-2);
		font-size: 12px;
		text-align: center;
	}
	.q.best {
		background: var(--accent-soft);
		color: var(--accent);
		font-weight: 600;
	}
	.path {
		flex: 1;
		min-width: 0;
	}
	.size {
		flex: none;
	}
</style>
