<script lang="ts">
	import { onDestroy } from 'svelte';
	import { api, type FileOp, type OpsView } from '#lib/api.ts';
	import { bytes } from '#lib/format.ts';
	import { locale, t, type Key } from '#lib/i18n.svelte.ts';
	import { toast } from '#lib/cart.svelte.ts';
	import PathLabel from '#lib/components/PathLabel.svelte';

	let view = $state<OpsView | null>(null);
	let failed = $state<string | null>(null);
	async function refresh() {
		try {
			view = await api.ops();
			failed = null;
		} catch (e) {
			failed = (e as Error).message;
		}
	}
	refresh();
	const timer = setInterval(refresh, 2000);
	onDestroy(() => clearInterval(timer));

	const proposed = $derived(view?.ops.filter((o) => o.status === 'proposed') ?? []);
	const active = $derived(
		view?.ops.filter((o) => o.status === 'queued' || o.status === 'running') ?? []
	);
	const past = $derived(
		view?.ops.filter((o) => !['proposed', 'queued', 'running'].includes(o.status)) ?? []
	);

	async function act(f: () => Promise<unknown>) {
		try {
			await f();
			await refresh();
		} catch (e) {
			toast((e as Error).message, true);
		}
	}
	const when = (s: number) =>
		new Date(s * 1000).toLocaleString(locale(), {
			day: 'numeric',
			month: 'short',
			hour: '2-digit',
			minute: '2-digit'
		});
	const pc = (o: FileOp) =>
		view?.running && view.running[0] === o.id && o.bytes
			? Math.min(100, (view.running[1] / o.bytes) * 100)
			: 0;
</script>

<h1>{t('ops.title')}</h1>
<p class="sub">{t('ops.intro')}</p>
{#if view && !view.actions}
	<p class="warn">{t('ops.off')}</p>
{/if}
{#if failed}<p class="error">{failed}</p>{/if}

{#snippet line(o: FileOp, kind: 'proposed' | 'active' | 'past')}
	<li class={['op', o.status]}>
		<div class="head">
			<b>{t(`ops.kind.${o.kind}` as Key)}</b>
			{#if o.kind === 'rename' || o.kind === 'mkdir'}<span>« {o.name} »</span>{/if}
			{#if o.bytes && o.kind !== 'rename' && o.kind !== 'mkdir'}<span class="muted"
					>{bytes(o.bytes)}</span
				>{/if}
			{#if o.rule}<span class="rule">{t('ops.by_rule', { name: o.rule })}</span>{/if}
			<span class="grow"></span>
			<span class={['status', o.status]}>{t(`ops.status.${o.status}` as Key)}</span>
			<span class="muted when">{when(o.finished ?? o.created)}</span>
		</div>
		{#if o.src}
			<div class="paths">
				<PathLabel path={o.src} online={false} reveal={false} />
				{#if o.dest && o.kind !== 'mkdir'}<span class="arrow" aria-hidden="true">→</span><PathLabel
						path={o.result ?? `${o.dest}${o.subdir ? `/${o.subdir}` : ''}`}
						online={false}
						reveal={false}
					/>{/if}
			</div>
		{:else if o.dest || o.result}
			<div class="paths">
				<PathLabel path={o.result ?? o.dest ?? ''} online={false} reveal={false} />
			</div>
		{/if}
		{#if o.status === 'running' && pc(o)}
			<div class="bar"><span style:width="{pc(o)}%"></span></div>
		{/if}
		{#if o.message}<p class="message">{o.message}</p>{/if}
		<div class="buttons">
			{#if kind === 'proposed'}
				<button class="primary" onclick={() => act(() => api.decideOps([o.id], true))}
					>{t('ops.approve')}</button
				>
				<button onclick={() => act(() => api.decideOps([o.id], false))}>{t('ops.refuse')}</button>
			{:else if kind === 'active'}
				<button onclick={() => act(() => api.cancelOp(o.id))}>{t('common.cancel')}</button>
			{:else if o.can_undo}
				<button onclick={() => act(() => api.undoOp(o.id))}>{t('ops.undo')}</button>
			{/if}
		</div>
	</li>
{/snippet}

{#if proposed.length}
	<section>
		<div class="title">
			<h2>{t('ops.proposed', { n: proposed.length })}</h2>
			<button
				class="primary"
				onclick={() =>
					act(() =>
						api.decideOps(
							proposed.map((o) => o.id),
							true
						)
					)}>{t('ops.approve_all')}</button
			>
			<button
				onclick={() =>
					act(() =>
						api.decideOps(
							proposed.map((o) => o.id),
							false
						)
					)}>{t('ops.refuse_all')}</button
			>
		</div>
		<ul>
			{#each proposed as o (o.id)}{@render line(o, 'proposed')}{/each}
		</ul>
	</section>
{/if}

<section>
	<h2>{t('ops.active')}</h2>
	{#if active.length}
		<ul>
			{#each active as o (o.id)}{@render line(o, 'active')}{/each}
		</ul>
	{:else}
		<p class="muted">{t('ops.none_active')}</p>
	{/if}
</section>

<section>
	<h2>{t('ops.history')}</h2>
	{#if past.length}
		<ul>
			{#each past as o (o.id)}{@render line(o, 'past')}{/each}
		</ul>
	{:else}
		<p class="muted">{view ? t('ops.none_past') : t('common.loading')}</p>
	{/if}
</section>

<style>
	h1 {
		margin: 0;
		font-size: 22px;
	}
	h2 {
		margin: 0;
		font-size: 16px;
	}
	section {
		margin-top: 22px;
		display: flex;
		flex-direction: column;
		gap: 8px;
	}
	.title {
		display: flex;
		align-items: center;
		gap: 8px;
		flex-wrap: wrap;
	}
	.title h2 {
		margin-inline-end: auto;
	}
	.sub {
		margin: 4px 0 0;
		color: var(--muted);
		max-width: 75ch;
	}
	.warn {
		padding: 8px 12px;
		border-radius: 8px;
		background: var(--dup-soft);
		color: var(--dup-strong);
	}
	.error {
		color: var(--bad);
	}
	ul {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: 6px;
	}
	.op {
		padding: 10px 12px;
		border: 1px solid var(--border);
		border-radius: var(--radius);
		background: var(--surface);
		display: flex;
		flex-direction: column;
		gap: 6px;
		font-size: 13px;
		min-width: 0;
	}
	.op.failed {
		border-inline-start: 4px solid var(--bad);
	}
	.op.proposed {
		border-inline-start: 4px solid var(--accent);
	}
	.head {
		display: flex;
		flex-wrap: wrap;
		align-items: baseline;
		gap: 4px 10px;
	}
	.grow {
		flex: 1;
	}
	.rule {
		padding: 1px 8px;
		border-radius: 10px;
		background: var(--accent-soft);
		font-size: 11px;
	}
	.status {
		font-size: 11px;
		font-weight: 600;
		text-transform: uppercase;
		letter-spacing: 0.03em;
		color: var(--muted);
	}
	.status.done {
		color: var(--ok);
	}
	.status.failed {
		color: var(--bad);
	}
	.status.running {
		color: var(--accent);
	}
	.when {
		font-size: 12px;
	}
	.paths {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 2px 8px;
		min-width: 0;
	}
	.paths :global(.path) {
		max-width: 100%;
	}
	.arrow {
		color: var(--muted);
	}
	.message {
		margin: 0;
		color: var(--bad);
	}
	.bar {
		height: 6px;
		border-radius: 3px;
		background: var(--surface-2);
		overflow: hidden;
	}
	.bar span {
		display: block;
		height: 100%;
		background: var(--accent);
	}
	.buttons {
		display: flex;
		gap: 6px;
	}
	.buttons:empty {
		display: none;
	}
	.primary {
		background: var(--accent);
		border-color: var(--accent);
		color: #fff;
	}
</style>
