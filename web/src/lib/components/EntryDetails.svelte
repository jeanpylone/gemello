<script lang="ts">
	import { api, type EntryDetails, type MediaMeta } from '#lib/api.ts';
	import { cart, toast } from '#lib/cart.svelte.ts';
	import { ago, bytes, count, percent } from '#lib/format.ts';
	import { locale, t, type Key } from '#lib/i18n.svelte.ts';
	import { fileKind } from '#lib/kinds.ts';
	import { reveal } from '#lib/reveal.ts';
	import FilePreview from './FilePreview.svelte';
	import PathLabel from './PathLabel.svelte';
	import TagPicker from './TagPicker.svelte';
	import PurgeDialog from './PurgeDialog.svelte';
	import Elsewhere from './Elsewhere.svelte';
	import FolderChooser from './FolderChooser.svelte';
	import { opsAllowed, queueOp } from '#lib/ops.ts';

	/** One file or folder: what it is, where its copies are, what to do. */
	let {
		id,
		folder = undefined,
		onchange
	}: {
		id: number;
		/** The folder it is in, when it was found by a search: a link to it. */
		folder?: number;
		onchange?: () => void;
	} = $props();

	// Organising: rename, move, copy, new folder (queued operations).
	let allowed = $state(false);
	opsAllowed().then((a) => (allowed = a));
	let renaming = $state<string | null>(null);
	let creating = $state<string | null>(null);
	let picking = $state<'move' | 'copy' | null>(null);

	let d = $state<EntryDetails | null>(null);
	let failed = $state<string | null>(null);
	$effect(() => {
		const want = id;
		d = null;
		failed = null;
		api
			.entry(want)
			.then((v) => {
				if (want !== id) return;
				d = v;
				if (!v) failed = t('files.gone');
			})
			.catch((e: Error) => (failed = e.message));
	});

	const day = (ns: number) =>
		new Date(ns / 1e6).toLocaleDateString(locale(), {
			day: 'numeric',
			month: 'short',
			year: 'numeric'
		});
	// What a photo, song or video says of itself.
	const taken = (secs: number) =>
		new Date(secs * 1000).toLocaleString(locale(), {
			day: 'numeric',
			month: 'long',
			year: 'numeric',
			hour: '2-digit',
			minute: '2-digit',
			timeZone: 'UTC'
		});
	const clock = (secs: number) => {
		const s = Math.round(secs);
		const h = Math.floor(s / 3600);
		const m = String(Math.floor((s % 3600) / 60)).padStart(h ? 2 : 1, '0');
		return `${h ? `${h}:` : ''}${m}:${String(s % 60).padStart(2, '0')}`;
	};
	const megapixels = (w: number, h: number) => (w * h) / 1e6;
	const disks = $derived(d ? new Set([d.volume, ...d.others.map((o) => o.volume)]).size : 0);
	let purging = $state(false);
	let where = $state(false);

	function done(r: { added: boolean; bytes: number; reason: string | null }) {
		cart.refresh();
		if (r.added) toast(t('files.added', { size: bytes(r.bytes) }));
		else toast(r.reason ?? t('files.refused'), true);
		onchange?.();
	}
	async function keepThis() {
		if (!d?.hash) return;
		try {
			done(await api.cartAdd({ kind: 'files', hash: d.hash, keep: d.entry_id }));
		} catch (e) {
			toast((e as Error).message, true);
		}
	}
	async function purge() {
		purging = false;
		if (!d) return;
		try {
			done(await api.cartAdd({ kind: 'purge', entry: d.entry_id }));
		} catch (e) {
			toast((e as Error).message, true);
		}
	}
	async function clean() {
		if (!d) return;
		try {
			const r = await api.cartClean(d.entry_id);
			cart.refresh();
			if (r.added) toast(t('rec.added', { n: r.added, size: bytes(r.bytes) }));
			else toast(t('explore.clean_none'), true);
			onchange?.();
		} catch (e) {
			toast((e as Error).message, true);
		}
	}
	const q = (o: Record<string, string | number>) =>
		new URLSearchParams(Object.entries(o).map(([k, v]) => [k, String(v)])).toString();
</script>

{#snippet metaFacts(m: MediaMeta)}
	<section>
		<h3>{t('meta.title')}</h3>
		<dl>
			{#if m.title}<dt>{t('meta.song')}</dt>
				<dd>{m.title}</dd>{/if}
			{#if m.artist}<dt>{t('meta.artist')}</dt>
				<dd><a href="/library?tab=music">{m.artist}</a></dd>{/if}
			{#if m.album}<dt>{t('meta.album')}</dt>
				<dd>
					{m.album}{#if m.track}<span class="muted">&nbsp;· {t('meta.track', { n: m.track })}</span
						>{/if}
				</dd>{/if}
			{#if m.year}<dt>{t('meta.year')}</dt>
				<dd>{m.year}</dd>{/if}
			{#if m.taken}<dt>{t('meta.taken')}</dt>
				<dd>{taken(m.taken)}</dd>{/if}
			{#if m.camera}<dt>{t('meta.camera')}</dt>
				<dd>{m.camera}</dd>{/if}
			{#if m.width && m.height}<dt>{t('meta.size')}</dt>
				<dd>
					{m.width} × {m.height}{#if megapixels(m.width, m.height) >= 1}<span class="muted">
							· {megapixels(m.width, m.height).toLocaleString(locale(), {
								maximumFractionDigits: 1
							})} Mpx</span
						>{/if}
				</dd>{/if}
			{#if m.duration}<dt>{t('meta.duration')}</dt>
				<dd class="mono">{clock(m.duration)}</dd>{/if}
			{#if m.lat != null && m.lon != null}<dt>{t('meta.place')}</dt>
				<dd>
					<a
						href="https://www.openstreetmap.org/?mlat={m.lat}&mlon={m.lon}#map=15/{m.lat}/{m.lon}"
						target="_blank"
						rel="noopener noreferrer">{m.lat.toFixed(4)}, {m.lon.toFixed(4)} ↗</a
					>
				</dd>{/if}
		</dl>
	</section>
{/snippet}

<div class="details">
	{#if failed}
		<p class="muted">{failed}</p>
	{:else if !d}
		<p class="muted">{t('common.loading')}</p>
	{:else}
		{#if d.dir}
			<div class="folder" aria-hidden="true">
				<svg viewBox="0 0 48 48"
					><path
						d="M5 13h14l4 4h20v20a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2z"
						fill="var(--accent-soft)"
						stroke="var(--accent)"
						stroke-width="2"
						stroke-linejoin="round"
					/></svg
				>
			</div>
		{:else}
			{#key d.entry_id}
				<div class="preview"><FilePreview id={d.entry_id} name={d.name} remote={d.remote} /></div>
			{/key}
		{/if}

		<div>
			<h2 title={d.name}>{d.name}</h2>
			<p class="muted">
				{bytes(d.size)}{#if d.dir && d.files !== undefined}
					· {t('common.files', { n: d.files })}{/if} · {t('files.modified', { date: day(d.mtime) })}
			</p>
		</div>

		{#if d.dir}
			{#if d.dup_bytes}
				<div class="status dup">
					{t('files.dir_dup', { size: bytes(d.dup_bytes), pc: percent(d.dup_bytes, d.size) })}
					<button class="link" onclick={() => (where = true)}>{t('explore.where')}</button>
				</div>
			{/if}
		{/if}
		{#if !d.dir && d.history.some((e) => e.kind === 'damaged')}
			<div class="status damaged">
				{t('files.damaged_long')} <a href="/integrity">{t('files.damaged_more')}</a>
			</div>
		{/if}
		{#if d.dir}
			<!-- shown above -->
		{:else if d.copies === 1}
			<div class="status unique">{t('files.unique_long')}</div>
		{:else if d.copies && d.copies > 1}
			<div class="status dup">{t('files.copies_long', { n: d.copies, disks })}</div>
		{:else if d.size > 0}
			<div class="status unknown">{t('files.unknown_long')}</div>
		{/if}

		<dl>
			{#if !d.dir}
				<dt>{t('files.type')}</dt>
				<dd>{t(`files.kind.${fileKind(d.name)}` as Key)}</dd>
				<dt>{t('files.hash')}</dt>
				<dd class="mono" title={d.hash ?? ''}>
					{d.hash ? `${d.hash.slice(0, 12)}…${d.hash.slice(-6)}` : t('files.no_hash')}
				</dd>
			{/if}
			<dt>{t('files.disk')}</dt>
			<dd>
				{d.volume}{#if !d.online && !d.remote}<span class="muted">&nbsp;· {t('files.offline')}</span
					>{/if}
			</dd>
			{#if d.apparent !== undefined}
				<dt>{t('files.apparent')}</dt>
				<dd>{bytes(d.apparent)}<span class="muted">&nbsp;· {t('files.apparent_why')}</span></dd>
			{/if}
			{#if d.freed !== undefined}
				<dt>{t('files.freed')}</dt>
				<dd>{bytes(d.freed)}<span class="muted">&nbsp;· {t('files.freed_why')}</span></dd>
			{/if}
			{#if d.changed_seen}
				<dt>{t('files.seen')}</dt>
				<dd>{ago(d.changed_seen)}</dd>
			{/if}
		</dl>

		{#if d.meta}
			{@render metaFacts(d.meta)}
		{/if}

		{#if !d.dir}
			<section>
				<h3>{t('files.where_title')}</h3>
				<ul class="copies">
					<li>
						<span class={['dot', d.online || d.remote ? 'on' : 'off']} aria-hidden="true"></span>
						<span class="grow">
							<small>{d.volume} · {t('files.this_copy')}</small>
							<PathLabel path={d.path} online={d.online || d.remote} />
						</span>
					</li>
					{#each d.others as o (o.entry_id)}
						<li>
							<span class={['dot', o.online || o.remote ? 'on' : 'off']} aria-hidden="true"></span>
							<span class="grow">
								<small
									>{o.volume}{#if !o.online && !o.remote}
										· {t('files.offline')}{/if}</small
								>
								<PathLabel path={o.path} online={o.online || o.remote} />
							</span>
						</li>
					{/each}
				</ul>
			</section>
		{:else}
			<p class="path"><PathLabel path={d.path} online={d.online || d.remote} /></p>
		{/if}

		{#if d.history.length}
			<section>
				<h3>{t('files.history')}</h3>
				<ul class="history">
					{#each d.history as e, i (i)}
						<li class={e.kind}>
							<span class="when">{day(e.at * 1e9)}</span>
							<span class="what">
								{t(`files.event.${e.kind}` as Key, { size: bytes(e.size ?? 0) })}
								{#if e.path}<PathLabel path={e.path} online={false} reveal={false} />{/if}
							</span>
						</li>
					{/each}
				</ul>
			</section>
		{/if}

		<section>
			<h3>{t('files.tags')}</h3>
			{#key d.entry_id}
				<TagPicker entries={[d.entry_id]} onchange={() => onchange?.()} />
			{/key}
		</section>

		{#if allowed}
			<section>
				<h3>{t('ops.organise')}</h3>
				{#if renaming !== null}
					<form
						class="inline"
						onsubmit={(e) => {
							e.preventDefault();
							const name = renaming?.trim();
							renaming = null;
							if (name && name !== d!.name)
								queueOp({ kind: 'rename', entry: d!.entry_id, name }, onchange);
						}}
					>
						<!-- svelte-ignore a11y_autofocus -->
						<input bind:value={renaming} aria-label={t('ops.new_name')} autofocus />
						<button type="submit" class="primary">{t('ops.rename')}</button>
						<button type="button" onclick={() => (renaming = null)}>{t('common.cancel')}</button>
					</form>
				{:else if creating !== null}
					<form
						class="inline"
						onsubmit={(e) => {
							e.preventDefault();
							const name = creating?.trim();
							creating = null;
							if (name) queueOp({ kind: 'mkdir', dest: d!.entry_id, name }, onchange);
						}}
					>
						<!-- svelte-ignore a11y_autofocus -->
						<input bind:value={creating} aria-label={t('ops.folder_name')} autofocus />
						<button type="submit" class="primary">{t('ops.create')}</button>
						<button type="button" onclick={() => (creating = null)}>{t('common.cancel')}</button>
					</form>
				{:else}
					<div class="actions">
						<button onclick={() => (renaming = d!.name)}>{t('ops.rename')}…</button>
						<button onclick={() => (picking = 'move')}>{t('ops.move')}…</button>
						<button onclick={() => (picking = 'copy')}>{t('ops.copy')}…</button>
						{#if d.dir}
							<button onclick={() => (creating = '')}>{t('ops.mkdir')}…</button>
						{/if}
					</div>
				{/if}
			</section>
		{/if}
		{#if picking}
			<FolderChooser
				title={t(picking === 'move' ? 'ops.move_title' : 'ops.copy_title', { name: d.name })}
				action={t(picking === 'move' ? 'ops.move_here' : 'ops.copy_here')}
				start={folder ?? null}
				onpick={(dest) => queueOp({ kind: picking!, entry: d!.entry_id, dest }, onchange)}
				onclose={() => (picking = null)}
			/>
		{/if}

		<div class="actions">
			{#if folder !== undefined}
				<a class="button" href="/files?node={folder}&sel={d.entry_id}">{t('files.open_folder')}</a>
			{/if}
			<button onclick={() => reveal(d!.path)}>{t('reveal.show')}</button>
			{#if d.dir}
				{#if d.dup_bytes}
					<button onclick={clean} title={t('explore.clean_hint')}>{t('explore.clean')}</button>
				{/if}
				<a class="button" href="/rules?{q({ entry: d.entry_id, path: d.path })}"
					>{t('explore.role')}</a
				>
				<a class="button" href="/folders?{q({ scope: 'dir', id: d.entry_id, path: d.path })}#local"
					>{t('explore.settings_dir')}</a
				>
			{:else}
				{#if d.copies && d.copies > 1 && d.hash}
					<button class="primary" onclick={keepThis}>{t('files.keep_this')}</button>
				{/if}
				<button class="danger" onclick={() => (purging = true)}>{t('files.purge')}</button>
			{/if}
		</div>

		{#if purging}
			<PurgeDialog
				files={[
					{
						name: d.name,
						size: d.size,
						copies: [{ path: d.path, volume: d.volume }, ...d.others]
					}
				]}
				onconfirm={purge}
				onclose={() => (purging = false)}
			/>
		{/if}
		{#if where}
			<Elsewhere id={d.entry_id} name={d.name} onclose={() => (where = false)} />
		{/if}
	{/if}
</div>

<style>
	.details {
		display: flex;
		flex-direction: column;
		gap: 14px;
		min-width: 0;
	}
	.preview {
		border-radius: 8px;
		overflow: hidden;
		background: var(--surface-2);
		max-height: 260px;
	}
	.folder svg {
		width: 72px;
		height: 72px;
	}
	h2 {
		margin: 0;
		font-size: 15px;
		font-weight: 600;
		word-break: break-all;
	}
	.inline {
		display: flex;
		gap: 6px;
		flex-wrap: wrap;
	}
	.inline input {
		flex: 1 1 160px;
		min-width: 0;
	}
	.history {
		margin: 0;
		padding: 0;
		list-style: none;
		font-size: 12px;
	}
	.history li {
		display: flex;
		gap: 10px;
		padding: 4px 0;
		border-bottom: 1px solid var(--border);
	}
	.history .when {
		flex: none;
		width: 92px;
		color: var(--muted);
		font-variant-numeric: tabular-nums;
	}
	.history .what {
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 2px;
	}
	.history .damaged .what {
		color: var(--bad);
		font-weight: 600;
	}
	.history .checked .what {
		color: var(--ok);
	}
	.status.damaged {
		background: var(--bad-soft);
		color: var(--bad);
		font-weight: 600;
	}
	h3 {
		margin: 0 0 6px;
		font-size: 11px;
		font-weight: 600;
		text-transform: uppercase;
		letter-spacing: 0.04em;
		color: var(--muted);
	}
	p {
		margin: 2px 0 0;
	}
	.status {
		padding: 10px 12px;
		border-radius: 8px;
		line-height: 1.45;
	}
	.status.unique {
		background: var(--unique-soft);
		color: var(--unique);
	}
	.status.dup {
		background: var(--dup-soft);
		color: var(--dup-strong);
	}
	.status.unknown {
		background: var(--surface-2);
		color: var(--muted);
	}
	.status .link {
		margin-inline-start: 6px;
	}
	dl {
		display: grid;
		grid-template-columns: max-content minmax(0, 1fr);
		gap: 6px 12px;
		margin: 0;
		font-size: 12px;
	}
	dt {
		color: var(--muted);
	}
	dd {
		margin: 0;
		min-width: 0;
		overflow-wrap: anywhere;
	}
	.copies {
		list-style: none;
		margin: 0;
		padding: 0;
	}
	.copies li {
		display: flex;
		gap: 8px;
		padding: 6px 0;
		border-top: 1px solid var(--border);
	}
	.copies small {
		display: block;
		color: var(--muted);
	}
	.grow {
		flex: 1;
		min-width: 0;
	}
	.dot {
		width: 8px;
		height: 8px;
		margin-top: 5px;
		border-radius: 50%;
		flex: none;
	}
	.dot.on {
		background: var(--accent);
	}
	.dot.off {
		background: var(--muted);
		opacity: 0.6;
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: 6px;
	}
	.actions button,
	.actions .button {
		font-size: 12px;
	}
	.actions .button {
		display: inline-flex;
		align-items: center;
		padding: 6px 12px;
		border: 1px solid var(--border);
		border-radius: 8px;
		color: inherit;
		text-decoration: none;
	}
	.actions .button:hover {
		border-color: var(--accent);
	}
	.primary {
		background: var(--accent);
		border-color: var(--accent);
		color: #fff;
	}
	.link {
		border: none;
		background: none;
		padding: 0;
		color: inherit;
		text-decoration: underline;
		font-weight: 600;
	}
	.danger {
		color: var(--danger, #b91c1c);
	}
</style>
