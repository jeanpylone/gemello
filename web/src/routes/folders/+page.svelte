<script lang="ts">
	import { api, FolderError, type BrowseView, type Folder, type FoldersView } from '#lib/api.ts';
	import { ago, bytes, count } from '#lib/format.ts';
	import { t, th } from '#lib/i18n.svelte.ts';
	import PathLabel from '#lib/components/PathLabel.svelte';

	let view = $state<FoldersView | null>(null);
	let error = $state<string | null>(null);
	let message = $state<string | null>(null);
	let path = $state('');
	let adding = $state(false);
	let browser = $state<BrowseView | null>(null);

	async function refresh() {
		try {
			view = await api.folders();
			error = null;
		} catch (e) {
			error = (e as Error).message;
		}
	}

	$effect(() => {
		refresh();
	});

	// Faster while something happens.
	const busy = $derived(
		!!view &&
			(view.analysing || view.folders.some((f) => f.scanning || f.pending || f.mode === 'pending'))
	);
	$effect(() => {
		const timer = setInterval(refresh, busy ? 1500 : 10000);
		return () => clearInterval(timer);
	});

	async function add(e?: Event) {
		e?.preventDefault();
		if (!path.trim()) return;
		adding = true;
		message = null;
		try {
			await api.addFolder(path.trim());
			path = '';
			browser = null;
			await refresh();
		} catch (e) {
			if (e instanceof FolderError) {
				error =
					e.code === 'not_a_folder'
						? t('folders.err.not_a_folder')
						: e.code === 'inside'
							? t('folders.err.inside', { path: e.path ?? '' })
							: e.code === 'unreachable'
								? t('folders.err.unreachable')
								: e.message;
			} else {
				error = (e as Error).message;
			}
		} finally {
			adding = false;
		}
	}

	async function open(p?: string) {
		try {
			browser = await api.browse(p);
			if (browser.path) path = browser.path;
		} catch (e) {
			error = (e as Error).message;
		}
	}

	async function remove(f: Folder) {
		if (!confirm(t('folders.remove_confirm', { path: f.path }))) return;
		const forget = confirm(t('folders.forget_confirm'));
		try {
			await api.removeFolder(f.id, forget);
			await refresh();
		} catch (e) {
			const m = (e as Error).message;
			error = m.includes('being scanned') ? t('folders.busy') : m;
		}
	}

	async function rescanAll() {
		try {
			await api.rescanFolders();
			message = t('folders.rescan_started');
			setTimeout(refresh, 500);
		} catch (e) {
			error = (e as Error).message;
		}
	}

	const badge = (f: Folder) =>
		f.scanning ? 'scanning' : (f.mode as 'pending' | 'watching' | 'polling' | 'offline');
</script>

<svelte:head><title>{t('folders.title')} · Gemello</title></svelte:head>

<div class="title">
	<div>
		<h1>{t('folders.title')}</h1>
		<p class="sub">{t('folders.intro')}</p>
	</div>
	{#if view?.folders.length}
		<button onclick={rescanAll}>{t('folders.rescan_all')}</button>
	{/if}
</div>

<form class="card add" onsubmit={add}>
	<h2>{t('folders.add')}</h2>
	<div class="row">
		<input
			class="mono"
			bind:value={path}
			placeholder="/home/…/Photos"
			spellcheck="false"
			autocomplete="off"
		/>
		<button type="button" onclick={() => (browser ? (browser = null) : open())}
			>{t('folders.browse')}</button
		>
		<button class="primary" disabled={adding || !path.trim()}>
			{adding ? t('folders.adding') : t('folders.add')}
		</button>
	</div>
	<p class="hint">{t('folders.add_hint')}</p>

	{#if browser}
		<div class="browser">
			<div class="where">
				{#if browser.path}
					<button
						type="button"
						disabled={!browser.parent}
						onclick={() => open(browser?.parent ?? undefined)}>↑ {t('folders.up')}</button
					>
					<span class="mono">{browser.path}</span>
				{:else}
					<strong>{t('folders.places')}</strong>
				{/if}
			</div>
			<ul>
				{#each browser.dirs as d (d.path)}
					<li>
						<button type="button" class="dir" onclick={() => open(d.path)}>
							<span aria-hidden="true">📁</span>
							<span>{d.name}</span>
							{#if !browser.path}<span class="mono hint">{d.path}</span>{/if}
						</button>
					</li>
				{:else}
					<li class="hint">{t('folders.no_subfolders')}</li>
				{/each}
			</ul>
			{#if browser.path}
				<button type="button" class="primary" disabled={adding} onclick={() => add()}
					>{t('folders.choose')}</button
				>
			{/if}
		</div>
	{/if}
</form>

{#if message}<p class="ok-line">✓ {message}</p>{/if}
{#if error}<p class="error">{error}</p>{/if}

{#if view}
	{#if view.folders.length}
		<p class="analysis hint">
			{#if view.analysing}
				<span class="badge acc">{t('folders.analysing')}</span>
			{:else if view.last_analysis}
				{t('folders.last_analysis', { when: ago(view.last_analysis) })}
			{/if}
		</p>
		<div class="list">
			{#each view.folders as f (f.id)}
				<article class="card folder">
					<div class="head">
						<div class="path">
							<PathLabel path={f.path} online={f.mode !== 'offline'} />
						</div>
						<span class="badge {badge(f)}">{t(`folders.badge.${badge(f)}`)}</span>
						<button class="danger" onclick={() => remove(f)}>{t('folders.remove')}</button>
					</div>
					<p class="state hint">
						{#if f.scanning}
							<span class="num"
								>{t('folders.scanning', {
									files: count(f.scanning.files),
									size: bytes(f.scanning.bytes)
								})}</span
							>
						{:else if f.mode === 'polling'}
							{t('folders.mode.polling', {
								reason: t(`folders.reason.${f.reason ?? 'disabled'}`)
							})}
						{:else}
							{t(`folders.mode.${f.mode}`)}
						{/if}
						{#if f.pending}· {t('folders.pending', { n: f.pending })}{/if}
					</p>
					<p class="when hint">
						{t('folders.last_scan', { when: ago(f.last_scan) })}
						{#if f.next_scan}· {t('folders.next_scan', { when: ago(f.next_scan) })}{/if}
					</p>
					{#if f.last_error && !f.scanning}<p class="error small">⚠ {f.last_error}</p>{/if}
				</article>
			{/each}
		</div>
	{:else}
		<p class="card empty">{@html th('folders.none')}</p>
	{/if}
{/if}

<style>
	.title {
		display: flex;
		align-items: flex-start;
		justify-content: space-between;
		gap: 16px;
	}
	.add {
		margin-bottom: 20px;
	}
	.row {
		display: flex;
		gap: 8px;
		flex-wrap: wrap;
	}
	.row input {
		flex: 1 1 280px;
		min-width: 0;
	}
	.hint {
		color: var(--muted);
		font-size: 12.5px;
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
	button.danger:hover {
		border-color: var(--dup);
		color: var(--dup);
	}
	.browser {
		margin-top: 12px;
		border: 1px solid var(--border);
		border-radius: 8px;
		padding: 10px;
		display: grid;
		gap: 10px;
	}
	.where {
		display: flex;
		align-items: center;
		gap: 10px;
		min-width: 0;
		overflow-wrap: anywhere;
	}
	.browser ul {
		list-style: none;
		margin: 0;
		padding: 0;
		max-height: 300px;
		overflow-y: auto;
	}
	.dir {
		display: flex;
		align-items: baseline;
		gap: 8px;
		width: 100%;
		text-align: start;
		border-color: transparent;
		background: none;
		padding: 5px 8px;
	}
	.dir:hover {
		background: var(--surface-2);
	}
	.ok-line {
		color: var(--ok);
	}
	.analysis {
		min-height: 1.4em;
		margin: 0 0 8px;
	}
	.list {
		display: grid;
		gap: 10px;
	}
	.head {
		display: flex;
		align-items: center;
		gap: 12px;
	}
	.path {
		flex: 1;
		min-width: 0;
		font-weight: 600;
	}
	.folder p {
		margin: 6px 0 0;
	}
	.badge.watching {
		background: color-mix(in srgb, var(--ok) 14%, transparent);
		color: var(--ok);
	}
	.badge.scanning,
	.badge.pending {
		background: var(--accent-soft);
		color: var(--accent);
	}
	.badge.offline {
		background: var(--dup-soft);
		color: var(--dup);
	}
	.small {
		font-size: 12.5px;
	}
	@media (max-width: 640px) {
		.title {
			flex-direction: column;
		}
		.head {
			flex-wrap: wrap;
		}
	}
</style>
