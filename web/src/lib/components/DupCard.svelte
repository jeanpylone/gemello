<script lang="ts">
	import { api, type DupGroup } from '#lib/api.ts';
	import { bytes } from '#lib/format.ts';
	import PathLabel from './PathLabel.svelte';
	import AddToCart from './AddToCart.svelte';
	import { t } from '#lib/i18n.svelte.ts';

	let { group }: { group: DupGroup } = $props();

	const IMG = /\.(jpe?g|png|gif|webp|bmp|tiff?)$/i;
	// A local copy of a picture: show it to help decide.
	const preview = $derived(group.files.find((f) => f.online && IMG.test(f.path)));
	let broken = $state(false);
</script>

<article class="card">
	<div class="head">
		<span class="badge dup num">{t('card.reclaimable', { size: bytes(group.reclaimable) })}</span>
		<span class="meta num">{t('card.copies', { n: group.files.length })} × {bytes(group.size)}</span
		>
		<span class="cart-slot"
			><AddToCart
				what={{ kind: 'files', hash: group.hash }}
				ids={group.files.map((f) => f.entry_id)}
			/></span
		>
	</div>
	<div class="body">
		{#if preview && !broken}
			<img
				class="thumb"
				src={api.thumbUrl(preview.entry_id)}
				alt=""
				loading="lazy"
				onerror={() => (broken = true)}
			/>
		{/if}
		<ul>
			{#each group.files as f (f.entry_id)}
				<li>
					<PathLabel path={f.path} online={f.online} />
					{#if f.hardlink}<span class="badge" title={t('card.hardlink_title')}
							>{t('card.hardlink')}</span
						>{/if}
					{#if f.remote}<span class="badge acc">{t('card.remote')}</span>{:else if !f.online}<span
							class="badge">{t('card.offline')}</span
						>{/if}
				</li>
			{/each}
		</ul>
	</div>
</article>

<style>
	.head {
		display: flex;
		align-items: center;
		gap: 8px;
		margin-bottom: 10px;
	}
	.meta {
		color: var(--muted);
		font-size: 13px;
		margin-inline-start: auto;
	}
	.body {
		display: flex;
		gap: 12px;
		align-items: flex-start;
	}
	.thumb {
		width: 72px;
		height: 72px;
		object-fit: cover;
		border-radius: 8px;
		background: var(--surface-2);
		flex: none;
	}
	ul {
		flex: 1;
		min-width: 0;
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
</style>
