<script lang="ts">
	import { api, type SimilarView } from '#lib/api.ts';
	import { bytes, count } from '#lib/format.ts';
	import { t, th } from '#lib/i18n.svelte.ts';
	import PathLabel from '#lib/components/PathLabel.svelte';

	// Hamming distance between fingerprints (of 64 bits).
	let distance = $state(6);
	let view = $state<SimilarView | null>(null);
	let error = $state<string | null>(null);
	let starting = $state(false);

	async function refresh() {
		try {
			view = await api.similar(distance);
			error = null;
		} catch (e) {
			error = (e as Error).message;
		}
	}

	$effect(() => {
		void distance;
		refresh();
	});

	// Follow the analysis while it runs.
	$effect(() => {
		if (!view?.running) return;
		const timer = setInterval(refresh, 1500);
		return () => clearInterval(timer);
	});

	async function analyse() {
		starting = true;
		try {
			await api.scanSimilar();
			await refresh();
		} catch (e) {
			error = (e as Error).message;
		} finally {
			starting = false;
		}
	}

	const total = $derived(view ? view.groups.reduce((s, g) => s + g.reclaimable, 0) : 0);
	const progress = $derived(
		view?.running && view.running[1] ? view.running[0] / view.running[1] : 0
	);
</script>

<svelte:head><title>{t('similar.title')} · Gemello</title></svelte:head>

<h1>{t('similar.title')}</h1>
<p class="sub">{t('similar.intro')}</p>

<section class="card bar">
	{#if view?.running}
		<div class="run">
			<span>{t('similar.running', { done: view.running[0], total: view.running[1] })}</span>
			<div class="meter"><div style:width="{progress * 100}%"></div></div>
		</div>
	{:else}
		<button class="primary" disabled={starting} onclick={analyse}>
			{view?.fingerprinted ? t('similar.analyse_new') : t('similar.analyse')}
		</button>
	{/if}
	{#if view}
		<span class="num stats">
			{@html th('similar.stats', { n: view.fingerprinted })}
			{#if view.undecodable}· {t('similar.undecodable', { n: view.undecodable })}{/if}
		</span>
	{/if}
	<label class="tolerance">
		<span>{t('similar.tolerance')}</span>
		<small>{t('similar.strict')}</small>
		<input type="range" min="1" max="7" step="1" bind:value={distance} />
		<small>{t('similar.loose')}</small>
	</label>
</section>

{#if error}<p class="error">{error}</p>{/if}

{#if view}
	{#if !view.fingerprinted && !view.running}
		<p class="card empty">{t('similar.never')}</p>
	{:else if view.groups.length}
		<p class="num summary">
			{@html th('similar.groups', { n: view.groups.length })} ·
			<span class="dup">{t('similar.reclaimable', { size: bytes(total) })}</span>
		</p>
		<div class="groups">
			{#each view.groups as g (g.photos[0].entry_id)}
				<article class="card group">
					<div class="strip">
						{#each g.photos as p (p.entry_id)}
							<figure class={{ best: p.best }}>
								<a
									href={api.previewUrl(p.entry_id)}
									target="_blank"
									rel="noopener"
									title={t('similar.open')}
								>
									<img src={api.thumbUrl(p.entry_id)} alt="" loading="lazy" />
								</a>
								<figcaption>
									<div class="tags">
										{#if p.best}
											<span class="badge ok" title={t('similar.best_title')}
												>★ {t('similar.best')}</span
											>
										{:else}
											<span class="badge" title={t('similar.difference_title')}
												>{t('similar.difference', { n: p.distance })}</span
											>
										{/if}
										{#if p.copies}<span class="badge acc"
												>{t('similar.copies', { n: p.copies })}</span
											>{/if}
									</div>
									<div class="num dims" dir="ltr">
										{count(p.width)} × {count(p.height)} · {bytes(p.size)}
									</div>
									<PathLabel path={p.path} online={p.online} />
								</figcaption>
							</figure>
						{/each}
					</div>
				</article>
			{/each}
		</div>
	{:else}
		<p class="card empty">{t('similar.none')}</p>
	{/if}
	<p class="hint">{t('similar.remote_note')}</p>
{/if}

<style>
	.bar {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 12px 24px;
		margin-bottom: 20px;
	}
	button.primary {
		background: var(--accent);
		border-color: var(--accent);
		color: #fff;
		font-weight: 600;
	}
	button:disabled {
		opacity: 0.5;
	}
	.run {
		display: grid;
		gap: 6px;
		min-width: 260px;
	}
	.meter {
		height: 6px;
		border-radius: 99px;
		background: var(--surface-2);
		overflow: hidden;
	}
	.meter div {
		height: 100%;
		background: var(--accent);
		transition: width 0.4s;
	}
	.stats {
		color: var(--muted);
	}
	.tolerance {
		display: flex;
		align-items: center;
		gap: 8px;
		margin-inline-start: auto;
	}
	.tolerance small {
		color: var(--muted);
	}
	.tolerance input {
		width: 140px;
	}
	.summary .dup {
		color: var(--dup);
		font-weight: 600;
	}
	.groups {
		display: grid;
		gap: 12px;
	}
	.strip {
		display: flex;
		gap: 12px;
		overflow-x: auto;
		padding-bottom: 4px;
	}
	figure {
		margin: 0;
		flex: 0 0 220px;
		min-width: 0;
		display: grid;
		gap: 8px;
		padding: 8px;
		border-radius: 10px;
		border: 1px solid transparent;
	}
	figure.best {
		border-color: var(--ok);
		background: color-mix(in srgb, var(--ok) 6%, transparent);
	}
	img {
		display: block;
		width: 100%;
		height: 150px;
		object-fit: cover;
		border-radius: 8px;
		background: var(--surface-2);
	}
	figcaption {
		display: grid;
		gap: 4px;
		min-width: 0;
		font-size: 12.5px;
	}
	.tags {
		display: flex;
		gap: 6px;
		flex-wrap: wrap;
	}
	.dims {
		color: var(--muted);
	}
	.hint {
		color: var(--muted);
		font-size: 12.5px;
		margin-top: 16px;
	}
	@media (max-width: 640px) {
		.tolerance {
			margin-inline-start: 0;
		}
		figure {
			flex-basis: 160px;
		}
		img {
			height: 110px;
		}
	}
</style>
