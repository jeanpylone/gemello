<script lang="ts">
	import type { Inclusion } from '#lib/api.ts';
	import { bytes, percent } from '#lib/format.ts';
	import PathLabel from './PathLabel.svelte';
	import AddToCart from './AddToCart.svelte';
	import { t } from '#lib/i18n.svelte.ts';

	let { inc }: { inc: Inclusion } = $props();
</script>

<article class="card">
	<div class="head">
		<span class="badge dup num">{t('card.reclaimable', { size: bytes(inc.reclaimable) })}</span>
		<span class={['badge', { acc: inc.kind === 'contained' }]}>
			{inc.kind === 'contained' ? t('card.contained') : t('card.scattered')}
		</span>
		<span class="meta num">{t('common.files', { n: inc.files })} · {bytes(inc.bytes)}</span>
		{#if inc.container}
			<span class="cart-slot"
				><AddToCart
					what={{ kind: 'included', dir: inc.dir.entry_id, container: inc.container.entry_id }}
					ids={[inc.dir.entry_id]}
				/></span
			>
		{/if}
	</div>
	<div class="row">
		<span class="tag">{t('card.folder')}</span>
		<PathLabel path={inc.dir.path} online={inc.dir.online} />
		{#if inc.dir.remote}<span class="badge acc">{t('card.remote')}</span>{/if}
	</div>
	{#if inc.container}
		<div class="row">
			<span class="tag in">{t('card.inside')}</span>
			<PathLabel path={inc.container.path} online={inc.container.online} />
			<span class="meta num"
				>{t('common.files', { n: inc.container_files })} · {t('card.share_of_it', {
					pct: percent(inc.bytes, inc.container_bytes)
				})}</span
			>
		</div>
		<a class="cmp" href="/compare?a={inc.dir.entry_id}&b={inc.container.entry_id}"
			>{t('card.compare')}</a
		>
	{:else}
		<p class="note">
			{t('card.scattered_note')}
		</p>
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
		white-space: nowrap;
	}
	.row {
		display: flex;
		align-items: center;
		gap: 8px;
		min-width: 0;
		margin-top: 4px;
	}
	.row :global(.path) {
		flex: 1;
		min-width: 0;
	}
	.tag {
		flex: none;
		min-width: 64px;
		font-size: 11px;
		font-weight: 700;
		text-transform: uppercase;
		color: var(--dup);
	}
	.tag.in {
		color: var(--ok);
	}
	.note {
		color: var(--muted);
		font-size: 12.5px;
		margin: 8px 0 0;
	}
	.cmp {
		display: inline-block;
		margin-top: 8px;
		font-size: 13px;
	}
</style>
