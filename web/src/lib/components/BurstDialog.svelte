<script lang="ts">
	import { api, type Shot } from '#lib/api.ts';
	import { cart } from '#lib/cart.svelte.ts';
	import { bytes } from '#lib/format.ts';
	import { t } from '#lib/i18n.svelte.ts';

	/** The photos of a burst side by side: tick those to keep, the others go. */
	let { id, onclose }: { id: number; onclose: (changed: boolean) => void } = $props();

	let shots = $state<Shot[] | null>(null);
	$effect(() => {
		api.burst(id).then((s) => (shots = s));
	});
	/** A RAW and its JPEG are one photo. */
	const photos = $derived.by(() => {
		const by = new Map<string, Shot[]>();
		for (const s of shots ?? []) {
			const stem = s.name.replace(/\.[^.]*$/, '').toLowerCase();
			by.set(stem, [...(by.get(stem) ?? []), s]);
		}
		return [...by.values()].map((files) => {
			// The browser shows the JPEG better than the RAW.
			const face = files.find((f) => /\.jpe?g$/i.test(f.name)) ?? files[0];
			return { face, files, taken: files.some((f) => cart.has([f.entry_id])) };
		});
	});
	let keep = $state(new Set<number>());
	function toggle(i: number) {
		const next = new Set(keep);
		if (!next.delete(i)) next.add(i);
		keep = next;
	}
	const going = $derived(photos.filter((p, i) => !keep.has(i) && !p.taken).flatMap((p) => p.files));
	const size = $derived(going.reduce((n, f) => n + f.size, 0));
	let busy = $state(false);
	async function run() {
		const kept = photos.find((p, i) => keep.has(i));
		if (!kept || !going.length || busy) return;
		busy = true;
		const ok = await cart.add({
			kind: 'versions',
			keep: kept.face.entry_id,
			remove: going.map((f) => f.entry_id)
		});
		busy = false;
		if (ok) dialog?.close();
	}
	let dialog = $state<HTMLDialogElement>();
	$effect(() => dialog?.showModal());
</script>

<dialog bind:this={dialog} onclose={() => onclose(false)}>
	<header>
		<h2>{t('library.burst', { n: photos.length })}</h2>
		<button onclick={() => dialog?.close()}>{t('common.close')}</button>
	</header>
	<p class="muted">{t('library.burst_hint')}</p>
	<ul>
		{#each photos as p, i (p.face.entry_id)}
			<li class={{ keep: keep.has(i), go: keep.size > 0 && !keep.has(i) }}>
				<button aria-pressed={keep.has(i)} disabled={p.taken} onclick={() => toggle(i)}>
					<img src={api.thumbUrl(p.face.entry_id, true)} alt={p.face.name} loading="lazy" />
					<span class="mark" aria-hidden="true">✓</span>
				</button>
				<small
					>{p.files.map((f) => f.name).join(' + ')} · {bytes(
						p.files.reduce((n, f) => n + f.size, 0)
					)}{p.taken ? ` · ${t('big.in_cart')}` : ''}</small
				>
			</li>
		{:else}
			<li class="muted">{t('common.loading')}</li>
		{/each}
	</ul>
	<footer>
		<button class="go" disabled={busy || keep.size === 0 || going.length === 0} onclick={run}
			>{keep.size === 0
				? t('library.burst_choose')
				: t('library.burst_go', { n: photos.length - keep.size, size: bytes(size) })}</button
		>
	</footer>
</dialog>

<style>
	dialog {
		width: min(1200px, calc(100% - 32px));
		max-height: calc(100vh - 40px);
		padding: 18px 20px;
		border: 1px solid var(--border);
		border-radius: 12px;
		background: var(--surface);
		color: var(--text);
	}
	dialog::backdrop {
		background: rgb(10 12 16 / 55%);
	}
	header {
		display: flex;
		align-items: center;
		justify-content: space-between;
	}
	h2 {
		margin: 0;
		font-size: 18px;
	}
	.muted {
		color: var(--muted);
	}
	ul {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(300px, 100%), 1fr));
		gap: 12px;
	}
	li button {
		position: relative;
		display: block;
		width: 100%;
		aspect-ratio: 3 / 2;
		padding: 0;
		border: 3px solid transparent;
		border-radius: 8px;
		overflow: hidden;
		background: var(--tile);
		cursor: pointer;
	}
	li img {
		width: 100%;
		height: 100%;
		object-fit: contain;
		display: block;
	}
	li small {
		color: var(--muted);
		overflow-wrap: anywhere;
	}
	.keep button {
		border-color: var(--ok);
	}
	.go button {
		opacity: 0.5;
	}
	.mark {
		display: none;
		position: absolute;
		top: 8px;
		inset-inline-end: 8px;
		width: 26px;
		height: 26px;
		border-radius: 50%;
		background: var(--ok);
		color: #fff;
		font-weight: 700;
		line-height: 26px;
	}
	.keep .mark {
		display: block;
	}
	footer {
		position: sticky;
		bottom: -18px;
		padding: 12px 0;
		background: var(--surface);
	}
	button.go:not(:disabled) {
		background: var(--accent);
		border-color: var(--accent);
		color: #fff;
	}
</style>
