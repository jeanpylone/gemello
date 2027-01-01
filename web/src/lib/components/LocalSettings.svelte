<script lang="ts">
	import { page } from '$app/state';
	import { api, type Local, type LocalsView, type Scope } from '#lib/api.ts';
	import { toast } from '#lib/cart.svelte.ts';
	import { bytes } from '#lib/format.ts';
	import { t, type Key } from '#lib/i18n.svelte.ts';
	import FolderPicker from '#lib/components/FolderPicker.svelte';
	import { files, ignoredIn, size } from '#lib/ignored.ts';
	import type { IgnoredCount } from '#lib/api.ts';

	let { onchange }: { onchange?: () => void } = $props();

	type Kind = Scope['kind'];
	const KINDS: Kind[] = ['global', 'node', 'volume', 'dir'];
	const UNITS = [
		['KB', 1024],
		['MB', 1024 * 1024],
		['GB', 1024 * 1024 * 1024]
	] as const;

	let view = $state<LocalsView | null>(null);
	let kind = $state<Kind>('global');
	let node = $state<number | null>(null);
	let volume = $state<number | null>(null);
	let folder = $state<{ entry_id: number; path: string } | null>(null);
	let min = $state<number | null>(null);
	let unit = $state(1024);
	let ignore = $state('');
	/** Hidden files and folders: a pattern like another, with its own box. */
	const HIDDEN = '.*';
	let hidden = $state(false);
	let saving = $state(false);

	async function load() {
		const was = view?.applying;
		view = await api.locals();
		if (was && !view.applying) onchange?.();
	}
	/** Opens the form on a place (from a disk of Sources). */
	export function choose(s: Scope, label: string) {
		edit(s, label);
		document.getElementById('local')?.scrollIntoView({ behavior: 'smooth' });
	}
	function left(c: IgnoredCount): string {
		if (!files(c)) return t('local.ignored_none');
		return t('local.ignored', { n: files(c), size: bytes(size(c)) });
	}
	function detail(c: IgnoredCount): string {
		return t('local.ignored_detail', {
			small: t('common.files', { n: c.small_files }),
			small_size: bytes(c.small_bytes),
			named: t('common.files', { n: c.named_files }),
			named_size: bytes(c.named_bytes)
		});
	}
	// From Explore: settings of a disk or a folder.
	{
		const u = page.url;
		const id = Number(u.searchParams.get('id'));
		const sc = u.searchParams.get('scope');
		if (id && sc === 'volume') {
			kind = 'volume';
			volume = id;
		} else if (id && sc === 'dir') {
			kind = 'dir';
			folder = { entry_id: id, path: u.searchParams.get('path') ?? `#${id}` };
		}
	}
	$effect(() => {
		load();
	});
	// While an analysis applies a change, follow it.
	$effect(() => {
		if (!view?.applying) return;
		const id = setInterval(load, 3000);
		return () => clearInterval(id);
	});

	function scope(): Scope | null {
		switch (kind) {
			case 'global':
				return { kind };
			case 'node':
				return node === null ? null : { kind, id: node };
			case 'volume':
				return volume === null ? null : { kind, id: volume };
			case 'dir':
				return folder ? { kind, id: folder.entry_id } : null;
		}
	}
	const same = (a: Scope, b: Scope) =>
		a.kind === b.kind && (a.kind === 'global' || (b.kind !== 'global' && a.id === b.id));
	const current = $derived.by(() => {
		const s = scope();
		return s ? view?.scopes.find((x) => same(x.scope, s)) : undefined;
	});

	// Show what is set for the chosen place.
	$effect(() => {
		const l = current?.local;
		if (l?.min_file_size !== undefined) {
			const u = [...UNITS].reverse().find(([, f]) => l.min_file_size! % f === 0) ?? UNITS[0];
			unit = u[1];
			min = l.min_file_size / u[1];
		} else {
			min = null;
		}
		hidden = l?.ignore?.includes(HIDDEN) ?? false;
		ignore = (l?.ignore ?? []).filter((p) => p !== HIDDEN).join('\n');
	});

	function edit(s: Scope, label: string) {
		kind = s.kind;
		if (s.kind === 'node') node = s.id;
		if (s.kind === 'volume') volume = s.id;
		if (s.kind === 'dir') folder = { entry_id: s.id, path: label };
	}

	async function put(local: Local) {
		const s = scope();
		if (!s) return;
		saving = true;
		try {
			await api.setLocal(s, local);
			toast(t('local.saved'));
			await load();
		} catch (e) {
			toast((e as Error).message, true);
		}
		saving = false;
	}
	function save() {
		const names = ignore
			.split('\n')
			.map((l) => l.trim())
			.filter((l) => l && l !== HIDDEN);
		if (hidden) names.unshift(HIDDEN);
		put({
			min_file_size: min === null || Number.isNaN(min) ? undefined : Math.round(min * unit),
			ignore: names.length ? names : undefined
		});
	}

	function where(s: Scope): string {
		return t(`local.${s.kind}` as Key);
	}
	function summary(l: Local): string {
		const parts: string[] = [];
		if (l.min_file_size !== undefined)
			parts.push(t('local.summary_min', { size: bytes(l.min_file_size) }));
		if (l.ignore?.includes(HIDDEN)) parts.push(t('local.summary_hidden'));
		const names = l.ignore?.filter((p) => p !== HIDDEN) ?? [];
		if (names.length) parts.push(t('local.summary_ignore', { names: names.join(', ') }));
		return parts.join(' · ');
	}
</script>

<section id="local">
	<h2>{t('local.title')}</h2>
	<p class="sub">{t('local.intro')}</p>
	{#if view?.applying}<p class="applying">{t('local.applying')}</p>{/if}
	{#if view}
		<p class="total" title={detail(ignoredIn(view, { kind: 'global' }))}>
			{t('local.ignored_total')}
			<b>{left(ignoredIn(view, { kind: 'global' }))}</b>
			{#if files(ignoredIn(view, { kind: 'global' }))}
				<span class="muted">· {detail(ignoredIn(view, { kind: 'global' }))}</span>
			{/if}
		</p>
	{/if}
	<div class="card">
		{#each view?.scopes ?? [] as s (JSON.stringify(s.scope))}
			<div class="row">
				<span class="badge">{where(s.scope)}</span>
				<span class="what">
					{#if s.label}<code>{s.label}</code>{/if}
					<small>{summary(s.local)}</small>
					{#if view}<small class="muted" title={detail(ignoredIn(view, s.scope))}
							>{left(ignoredIn(view, s.scope))}</small
						>{/if}
				</span>
				<button class="link" onclick={() => edit(s.scope, s.label)}>{t('local.edit')}</button>
			</div>
		{:else}
			<p class="muted">{t('local.none')}</p>
		{/each}
	</div>

	<div class="card form">
		<span id="lw">{t('local.where')}</span>
		<div class="where" role="radiogroup" aria-labelledby="lw">
			{#each KINDS as k (k)}
				<label class={['choice', kind === k && 'on']}>
					<input type="radio" name="scope" value={k} bind:group={kind} />
					{t(`local.${k}` as Key)}
				</label>
			{/each}
		</div>
		{#if kind === 'node'}
			<span></span>
			<select bind:value={node} aria-label={t('local.node')}>
				{#each view?.nodes ?? [] as [id, name] (id)}<option value={id}>{name}</option>{/each}
			</select>
		{:else if kind === 'volume'}
			<span></span>
			<select bind:value={volume} aria-label={t('local.volume')}>
				{#each view?.volumes ?? [] as [id, name] (id)}<option value={id}>{name}</option>{/each}
			</select>
		{:else if kind === 'dir'}
			<span></span>
			<FolderPicker id="ld" bind:value={folder} />
		{/if}

		<label for="lm">{t('local.min')}</label>
		<div class="min">
			<input id="lm" type="number" min="0" step="any" bind:value={min} />
			<select bind:value={unit} aria-label={t('local.unit')}>
				{#each UNITS as [name, f] (name)}<option value={f}>{name}</option>{/each}
			</select>
			<small class="muted">{t('local.min_hint')}</small>
		</div>

		<label for="li">{t('local.ignore')}</label>
		<div>
			<textarea id="li" rows="3" bind:value={ignore} placeholder="node_modules&#10;*.tmp"
			></textarea>
			<small class="muted">{t('local.ignore_hint')}</small>
		</div>

		<span></span>
		<div>
			<label class="hidden"
				><input type="checkbox" bind:checked={hidden} /> {t('local.hidden')}</label
			>
			<small class="muted">{t('local.hidden_hint')}</small>
		</div>

		<span></span>
		<div class="buttons">
			<button class="primary" disabled={!scope() || saving} onclick={save}>{t('local.save')}</button
			>
			{#if current}
				<button disabled={saving} onclick={() => put({})}>{t('local.reset')}</button>
			{/if}
		</div>
	</div>
</section>

<style>
	section {
		margin: 28px 0;
	}
	h2 {
		font-size: 15px;
		margin: 0 0 10px;
	}
	.sub,
	.muted {
		color: var(--muted);
	}
	.total {
		font-size: 13.5px;
		margin: 0 0 10px;
	}
	.applying {
		color: var(--accent);
		font-size: 13px;
	}
	.card + .card {
		margin-top: 12px;
	}
	.row {
		display: flex;
		gap: 12px;
		align-items: center;
		padding: 8px 0;
		border-top: 1px solid var(--border);
		font-size: 13.5px;
	}
	.row:first-child {
		border-top: 0;
	}
	.what {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 2px;
	}
	.what code {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.badge {
		font-size: 12px;
		padding: 2px 8px;
		border-radius: 10px;
		background: var(--bg-soft, rgba(127, 127, 127, 0.12));
		white-space: nowrap;
	}
	.form {
		display: grid;
		grid-template-columns: max-content minmax(0, 1fr);
		gap: 10px 16px;
		align-items: start;
	}
	.where {
		display: flex;
		flex-wrap: wrap;
		gap: 6px;
	}
	.choice {
		border: 1px solid var(--border);
		border-radius: 8px;
		padding: 4px 10px;
		cursor: pointer;
		font-size: 13px;
	}
	.choice input {
		display: none;
	}
	.choice.on {
		border-color: var(--accent);
		color: var(--accent);
	}
	.min {
		display: flex;
		gap: 8px;
		align-items: center;
		flex-wrap: wrap;
	}
	.min input {
		width: 110px;
	}
	.hidden {
		display: flex;
		gap: 8px;
		align-items: center;
	}
	textarea {
		width: 100%;
		box-sizing: border-box;
		font-family: var(--mono, monospace);
	}
	.link {
		background: none;
		border: 0;
		color: var(--accent);
		cursor: pointer;
		font-size: 12.5px;
	}
	.primary {
		background: var(--accent);
		border-color: var(--accent);
		color: #fff;
		font-weight: 600;
	}
	.buttons {
		display: flex;
		gap: 8px;
	}
	small {
		display: block;
		font-size: 12px;
	}
	.min small {
		display: inline;
	}
</style>
