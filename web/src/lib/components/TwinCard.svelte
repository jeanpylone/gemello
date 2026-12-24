<script lang="ts">
	import type { TwinGroup } from '#lib/api.ts';
	import { bytes } from '#lib/format.ts';
	import PathLabel from './PathLabel.svelte';
	import AddToCart from './AddToCart.svelte';
	import { t } from '#lib/i18n.svelte.ts';

	let { group }: { group: TwinGroup } = $props();
	const layouts = $derived(new Set(group.dirs.map((d) => d.variant)).size);
</script>

<article class="card">
	<div class="head">
		<span class="badge dup num">{t('card.reclaimable', { size: bytes(group.reclaimable) })}</span>
		<span class="badge {group.kind === 'identical' ? 'acc' : ''}">
			{group.kind === 'identical' ? t('card.identical') : t('card.same_content', { n: layouts })}
		</span>
		<span class="meta num">
			{t('common.folders', { n: group.dirs.length })} × {bytes(group.bytes)} · {t('common.files', {
				n: group.files
			})}
		</span>
		<span class="cart-slot"
			><AddToCart
				what={{ kind: 'folders', entries: group.dirs.map((d) => d.entry_id) }}
				ids={group.dirs.map((d) => d.entry_id)}
			/></span
		>
	</div>
	<ul>
		{#each group.dirs as d (d.entry_id)}
			<li>
				{#if layouts > 1}<span class="layout">{String.fromCharCode(65 + (d.variant % 26))}</span
					>{/if}
				<PathLabel path={d.path} online={d.online} />
				{#if d.remote}<span class="badge acc">{t('card.remote')}</span>{:else if !d.online}<span
						class="badge">{t('card.offline')}</span
					>{/if}
			</li>
		{/each}
	</ul>
	{#if group.dirs.length >= 2}
		<a class="cmp" href="/compare?a={group.dirs[0].entry_id}&b={group.dirs[1].entry_id}"
			>{t('card.compare')}</a
		>
	{/if}
</article>

<style>
	.head {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
		margin-bottom: 10px;
	}
	.meta {
		color: var(--muted);
		font-size: 13px;
		margin-inline-start: auto;
	}
	ul {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 4px;
	}
	li {
		display: flex;
		align-items: center;
		gap: 8px;
		min-width: 0;
	}
	li :global(.path) {
		flex: 1;
		min-width: 0;
	}
	.cmp {
		display: inline-block;
		margin-top: 8px;
		font-size: 13px;
	}
	.layout {
		flex: none;
		width: 18px;
		height: 18px;
		border-radius: 4px;
		background: var(--surface-2);
		color: var(--muted);
		font-size: 11px;
		font-weight: 700;
		display: grid;
		place-items: center;
	}
</style>
