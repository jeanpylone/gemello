<script lang="ts">
	// "Add to cart" for a group shown on any page.
	import type { Addition } from '#lib/api.ts';
	import { cart } from '#lib/cart.svelte.ts';
	import { t } from '#lib/i18n.svelte.ts';

	let { what, ids }: { what: Addition; ids: number[] } = $props();
	let busy = $state(false);
	const inCart = $derived(cart.has(ids));

	async function add() {
		busy = true;
		await cart.add(what);
		busy = false;
	}
</script>

{#if inCart}
	<a class="add in" href="/cart">✓ {t('cart.in_cart')}</a>
{:else}
	<button class="add" disabled={busy} onclick={add}>{t('cart.add')}</button>
{/if}

<style>
	.add {
		font-size: 12.5px;
		padding: 3px 10px;
		border-radius: 7px;
		white-space: nowrap;
	}
	button.add {
		background: var(--accent);
		border-color: var(--accent);
		color: #fff;
		font-weight: 600;
		cursor: pointer;
	}
	a.in {
		color: var(--ok);
		border: 1px solid var(--border);
	}
</style>
