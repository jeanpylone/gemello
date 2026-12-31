<script lang="ts">
	import { untrack } from 'svelte';
	import { replaceState } from '$app/navigation';
	import { page } from '$app/state';
	import { api, type AlikeGroup, type AlikeKind, type AlikeList } from '#lib/api.ts';
	import { cart, toast } from '#lib/cart.svelte.ts';
	import { bytes, count, duration, splitPath } from '#lib/format.ts';
	import { locale, t, type Key } from '#lib/i18n.svelte.ts';
	import FilePreview from './FilePreview.svelte';
	import PathLabel from './PathLabel.svelte';

	/** The same video, sound or document in several versions. */
	const PAGE = 50;
	const KINDS: { id: AlikeKind; label: Key }[] = [
		{ id: 'video', label: 'library.videos' },
		{ id: 'audio', label: 'alike.sounds' },
		{ id: 'document', label: 'alike.documents' }
	];
	const asked = page.url.searchParams.get('show');
	let kind = $state<AlikeKind>(KINDS.find((k) => k.id === asked)?.id ?? 'video');
	let list = $state<AlikeList | null>(null);
	let failed = $state('');
	let loading = $state(false);
	/** Said not to be the same, until the page is left. */
	let gone = $state<string[]>([]);
	/** The version to keep of each; the first by default. */
	let chosen = $state<Record<string, number>>({});
	/** The version looked at. */
	let shown = $state<number | null>(null);

	async function load(more = false) {
		loading = true;
		const of = kind;
		try {
			const r = await api.alike(of, more && list ? list.groups.length : 0, PAGE);
			if (of !== kind) return;
			list = more && list ? { ...r, groups: [...list.groups, ...r.groups] } : r;
			failed = '';
		} catch (e) {
			failed = (e as Error).message;
		}
		loading = false;
	}
	$effect(() => {
		void kind;
		untrack(() => {
			list = null;
			shown = null;
			load();
		});
	});
	function show(k: AlikeKind) {
		kind = k;
		replaceState(`?show=${k}`, {});
	}

	const kept = (g: AlikeGroup) => chosen[g.key] ?? 0;
	const taken = (g: AlikeGroup) => cart.has(g.versions.flatMap((v) => v.entries));
	const keep = (g: AlikeGroup) =>
		cart.add({
			kind: 'versions',
			keep: g.versions[kept(g)].entries[0],
			remove: g.versions.filter((_, i) => i !== kept(g)).flatMap((v) => v.entries)
		});
	async function dismiss(g: AlikeGroup, yes: boolean) {
		try {
			await (yes ? api.notDuplicate(g.key) : api.undoNotDuplicate(g.key));
			gone = yes ? [...gone, g.key] : gone.filter((k) => k !== g.key);
		} catch (e) {
			toast((e as Error).message, true);
		}
	}

	type Version = AlikeGroup['versions'][number];
	const day = (ns: number) =>
		new Date(ns / 1e6).toLocaleDateString(locale(), { dateStyle: 'medium' });
	/** What tells a version from the others. */
	function facts(v: Version): string {
		if (kind === 'document') return day(v.mtime);
		const rate = v.seconds ? Math.round((v.size * 8) / v.seconds / 1000) : 0;
		return [
			v.width && v.height ? `${v.width}×${v.height}` : '',
			rate ? `${count(rate)} kb/s` : '',
			v.seconds ? duration(v.seconds) : ''
		]
			.filter(Boolean)
			.join(' · ');
	}
</script>

<div class="seg" role="group" aria-label={t('triage.versions')}>
	{#each KINDS as k, i (k.id)}
		<button aria-pressed={kind === k.id} onclick={() => show(k.id)}
			>{t(k.label)}{#if list?.counts[i]}
				<span class="n">{count(list.counts[i])}</span>{/if}</button
		>
	{/each}
</div>
<p class="muted">{t(`alike.${kind}`)}</p>

{#if failed}
	<p class="error" role="alert">{failed}</p>
{:else if !list}
	<p class="muted" role="status">{t('common.loading')}</p>
{:else}
	{#if list.total}
		<p><b>{t('alike.total', { n: list.total, size: bytes(list.bytes) })}</b></p>
	{:else}
		<p>{t('alike.none')}</p>
	{/if}
	{#if list.needs}
		<p class="muted">{t('alike.needs', { tool: list.needs })}</p>
	{:else if list.progress.left}
		<p class="muted">{t('alike.left', { n: list.progress.left })}</p>
	{/if}
	<ul>
		{#each list.groups as g (g.key)}
			{@const off = gone.includes(g.key)}
			{@const inCart = taken(g)}
			<li class={['card', { done: off || inCart }]}>
				<div class="head">
					<b>{splitPath(g.versions[0].path)[1]}</b>
					<span class="grow"></span>
					{#if off}
						<button class="link" onclick={() => dismiss(g, false)}>{t('triage.undo')}</button>
					{:else if inCart}
						<span class="muted">{t('big.in_cart')}</span>
					{:else}
						<button class="link" onclick={() => dismiss(g, true)}>{t('triage.not_dup')}</button>
						<button onclick={() => keep(g)}>{t('library.songs_keep')}</button>
					{/if}
				</div>
				{#if !off}
					{#each g.versions as v, i (v.entries[0])}
						{@const id = v.entries[0]}
						<div class="version">
							<label>
								<input
									type="radio"
									name="v{g.key}"
									checked={kept(g) === i}
									disabled={inCart}
									onchange={() => (chosen[g.key] = i)}
								/>
								{#if kind === 'video'}
									<img
										src={api.thumbUrl(id)}
										alt=""
										loading="lazy"
										onerror={(e) => ((e.currentTarget as HTMLElement).style.visibility = 'hidden')}
									/>
								{/if}
								<span class="format">{v.format}</span>
								<span class="path"
									><PathLabel path={v.path} online={v.online} reveal={false} /></span
								>
								{#if v.entries.length > 1}<span class="muted">×{v.entries.length}</span>{/if}
							</label>
							<span class="muted facts">{facts(v)}</span>
							<span class="size">{bytes(v.size)}</span>
							<button
								class="link"
								aria-expanded={shown === id}
								onclick={() => (shown = shown === id ? null : id)}>{t('alike.look')}</button
							>
						</div>
						{#if shown === id}
							<div class="preview"><FilePreview {id} name={splitPath(v.path)[1]} /></div>
						{/if}
					{/each}
				{/if}
			</li>
		{/each}
	</ul>
	{#if list.groups.length < list.total}
		<button class="more" disabled={loading} onclick={() => load(true)}
			>{t('files.more', { n: count(Math.min(PAGE, list.total - list.groups.length)) })}</button
		>
	{/if}
{/if}

<style>
	.muted {
		color: var(--muted);
	}
	.error {
		color: var(--bad);
	}
	p {
		margin: 10px 0;
		max-width: 75ch;
	}
	.seg {
		display: inline-flex;
		border: 1px solid var(--border);
		border-radius: 8px;
		overflow: hidden;
	}
	.seg button {
		border: 0;
		border-radius: 0;
		background: var(--surface);
		color: var(--muted);
	}
	.seg button[aria-pressed='true'] {
		background: var(--accent-soft);
		color: var(--accent);
		font-weight: 600;
	}
	.n {
		margin-inline-start: 5px;
		font-size: 12px;
		font-variant-numeric: tabular-nums;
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
		min-width: 0;
	}
	.done {
		opacity: 0.55;
	}
	.head {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 4px 12px;
		margin-bottom: 4px;
		overflow-wrap: anywhere;
	}
	.grow {
		flex: 1;
	}
	.version {
		display: flex;
		flex-wrap: wrap;
		gap: 2px 14px;
		align-items: center;
		padding: 4px 0;
		font-size: 13px;
	}
	label {
		display: flex;
		flex: 1 1 340px;
		min-width: 0;
		gap: 10px;
		align-items: center;
	}
	img {
		width: 72px;
		height: 44px;
		object-fit: cover;
		border-radius: 4px;
		background: var(--surface-2);
		flex: none;
	}
	.format {
		flex: none;
		min-width: 52px;
		padding: 1px 8px;
		border-radius: 6px;
		background: var(--surface-2);
		font-size: 12px;
		text-align: center;
	}
	.path {
		flex: 1;
		min-width: 0;
	}
	.facts,
	.size {
		flex: none;
		font-variant-numeric: tabular-nums;
	}
	.preview {
		margin: 4px 0 10px;
	}
	.more {
		display: block;
		margin: 16px auto 0;
	}
</style>
