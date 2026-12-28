<script lang="ts">
	import { createBLAKE3 } from 'hash-wasm';
	import { api, type HaveAnswer, type HaveStatus } from '#lib/api.ts';
	import { bytes, count } from '#lib/format.ts';
	import { locale, t, type Key } from '#lib/i18n.svelte.ts';
	import PathLabel from '#lib/components/PathLabel.svelte';

	/** Files from elsewhere, looked up by their fingerprint, computed here. */
	type Row = { name: string; size: number; file: File; answer?: HaveAnswer };
	let rows = $state<Row[]>([]);
	let busy = $state(false);
	let done = $state(0);
	let doneBytes = $state(0);
	let toHash = $state(0);
	let toHashBytes = $state(0);
	let failed = $state<string | null>(null);
	let only = $state<HaveStatus | null>(null);
	let over = $state(false);
	let cancel = false;

	const ORDER: HaveStatus[] = ['new', 'unsure', 'deleted', 'had', 'have', 'empty'];
	const counts = $derived.by(() => {
		const c: Partial<Record<HaveStatus, number>> = {};
		for (const r of rows) if (r.answer) c[r.answer.status] = (c[r.answer.status] ?? 0) + 1;
		return c;
	});
	const shown = $derived(
		rows
			.filter((r) => !only || r.answer?.status === only)
			.sort(
				(a, b) =>
					ORDER.indexOf(a.answer?.status ?? 'new') - ORDER.indexOf(b.answer?.status ?? 'new') ||
					a.name.localeCompare(b.name)
			)
	);

	async function ask(list: Row[], hashes?: string[]) {
		for (let i = 0; i < list.length; i += 1000) {
			const part = list.slice(i, i + 1000);
			const answers = await api.have(part.map((r, j) => ({ size: r.size, hash: hashes?.[i + j] })));
			part.forEach((r, j) => (r.answer = answers[j]));
		}
	}

	async function fingerprint(file: File): Promise<string | null> {
		const h = await createBLAKE3(256);
		h.init();
		const STEP = 8 * 2 ** 20;
		for (let at = 0; at < file.size; at += STEP) {
			if (cancel) return null;
			const buf = await file.slice(at, at + STEP).arrayBuffer();
			h.update(new Uint8Array(buf));
			doneBytes += buf.byteLength;
		}
		return h.digest('hex');
	}

	async function check(files: { file: File; name: string }[]) {
		if (!files.length) return;
		cancel = false;
		failed = null;
		only = null;
		busy = true;
		done = doneBytes = 0;
		rows = files.map((f) => ({ name: f.name, size: f.file.size, file: f.file }));
		try {
			// Sizes first: a size never seen needs no fingerprint.
			await ask(rows);
			const need = rows.filter((r) => r.answer?.status === 'need_hash');
			toHash = need.length;
			toHashBytes = need.reduce((s, r) => s + r.size, 0);
			const hashes: string[] = [];
			const ready: Row[] = [];
			for (const r of need) {
				const h = await fingerprint(r.file);
				if (h === null) break;
				hashes.push(h);
				ready.push(r);
				done++;
				// Answers as they come, in small batches.
				if (ready.length === 50) {
					await ask(ready.splice(0), hashes.splice(0));
				}
			}
			if (ready.length) await ask(ready, hashes);
		} catch (e) {
			failed = (e as Error).message;
		} finally {
			busy = false;
		}
	}

	function picked(list: FileList | null) {
		if (!list) return;
		check([...list].map((f) => ({ file: f, name: f.webkitRelativePath || f.name })));
	}

	// Dropped folders are walked.
	async function walk(entry: FileSystemEntry, out: { file: File; name: string }[]) {
		if (entry.isFile) {
			const file = await new Promise<File>((ok, ko) => (entry as FileSystemFileEntry).file(ok, ko));
			out.push({ file, name: entry.fullPath.replace(/^\//, '') });
		} else if (entry.isDirectory) {
			const reader = (entry as FileSystemDirectoryEntry).createReader();
			for (;;) {
				const batch = await new Promise<FileSystemEntry[]>((ok, ko) => reader.readEntries(ok, ko));
				if (!batch.length) break;
				for (const e of batch) await walk(e, out);
			}
		}
	}
	async function drop(e: DragEvent) {
		e.preventDefault();
		over = false;
		const items = [...(e.dataTransfer?.items ?? [])];
		const entries = items.map((i) => i.webkitGetAsEntry?.()).filter((x) => !!x);
		if (entries.length) {
			const out: { file: File; name: string }[] = [];
			busy = true;
			for (const en of entries) await walk(en, out);
			busy = false;
			check(out);
		} else picked(e.dataTransfer?.files ?? null);
	}

	const st = (r: Row): HaveStatus => r.answer?.status ?? 'need_hash';
	const date = (s: number) =>
		new Date(s * 1000).toLocaleDateString(locale(), {
			day: 'numeric',
			month: 'short',
			year: 'numeric'
		});
</script>

<h1>{t('have.title')}</h1>
<p class="sub">{t('have.intro')}</p>

<div
	class={['drop', { over }]}
	role="region"
	aria-label={t('have.drop')}
	ondragover={(e) => {
		e.preventDefault();
		over = true;
	}}
	ondragleave={() => (over = false)}
	ondrop={drop}
>
	<p>{t('have.drop')}</p>
	<div class="buttons">
		<label class="button primary"
			>{t('have.pick_files')}<input
				type="file"
				multiple
				onchange={(e) => picked(e.currentTarget.files)}
			/></label
		>
		<label class="button"
			>{t('have.pick_folder')}<input
				type="file"
				webkitdirectory
				onchange={(e) => picked(e.currentTarget.files)}
			/></label
		>
	</div>
	<p class="muted small">{t('have.private')}</p>
</div>

{#if failed}<p class="error">{failed}</p>{/if}

{#if busy && toHash}
	<div class="progress">
		<span
			>{t('have.hashing', {
				done: count(done),
				total: count(toHash),
				size: bytes(doneBytes),
				all: bytes(toHashBytes)
			})}</span
		>
		<div class="bar">
			<span style:width="{toHashBytes ? (doneBytes / toHashBytes) * 100 : 0}%"></span>
		</div>
		<button onclick={() => (cancel = true)}>{t('have.stop')}</button>
	</div>
{/if}

{#if rows.length}
	<div class="summary" role="group" aria-label={t('have.filter')}>
		<button aria-pressed={only === null} onclick={() => (only = null)}
			>{t('have.all', { n: rows.length })}</button
		>
		{#each ORDER as s (s)}
			{#if counts[s]}
				<button
					class={['chip', s]}
					aria-pressed={only === s}
					onclick={() => (only = only === s ? null : s)}
					>{t(`have.count.${s}` as Key, { n: counts[s] })}</button
				>
			{/if}
		{/each}
	</div>
	<ul class="rows">
		{#each shown.slice(0, 2000) as r, i (i)}
			{@render line(r)}
		{/each}
	</ul>
	{#if shown.length > 2000}<p class="muted">{t('have.more', { n: shown.length - 2000 })}</p>{/if}
{/if}

{#snippet line(r: Row)}
	<li>
		<div class="top">
			<span class={['badge', st(r)]}>{t(`have.status.${st(r)}` as Key)}</span>
			<span class="name" title={r.name}>{r.name}</span>
			<span class="muted size">{bytes(r.size)}</span>
		</div>
		{#if r.answer?.copies?.length}
			<div class="detail">
				{#each r.answer.copies.slice(0, 3) as c (c.entry_id)}
					<PathLabel path={c.path} online={c.online || c.remote} />
				{/each}
				{#if r.answer.copies.length > 3}<span class="muted"
						>{t('have.and_more', { n: r.answer.copies.length - 3 })}</span
					>{/if}
			</div>
		{:else if r.answer?.deleted}
			<div class="detail muted">{t('have.deleted_on', { date: date(r.answer.deleted) })}</div>
		{:else if r.answer?.past?.length}
			<div class="detail">
				<span class="muted">{t('have.was_at', { date: date(r.answer.past[0][1]) })}</span>
				<PathLabel path={r.answer.past[0][0]} online={false} reveal={false} />
			</div>
		{:else if st(r) === 'unsure'}
			<div class="detail muted">{t('have.unsure_hint')}</div>
		{/if}
	</li>
{/snippet}

<style>
	h1 {
		margin: 0;
		font-size: 22px;
	}
	.sub {
		margin: 4px 0 16px;
		color: var(--muted);
		max-width: 75ch;
	}
	.drop {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 10px;
		padding: 28px 16px;
		border: 2px dashed var(--border);
		border-radius: var(--radius);
		background: var(--surface);
		text-align: center;
	}
	.drop.over {
		border-color: var(--accent);
		background: var(--accent-soft);
	}
	.drop p {
		margin: 0;
	}
	.buttons {
		display: flex;
		gap: 8px;
		flex-wrap: wrap;
		justify-content: center;
	}
	.button {
		position: relative;
		cursor: pointer;
		padding: 7px 14px;
		border: 1px solid var(--border);
		border-radius: 8px;
		background: var(--surface);
		font-weight: 600;
		font-size: 13px;
	}
	.button.primary {
		background: var(--accent);
		border-color: var(--accent);
		color: #fff;
	}
	.button:focus-within {
		outline: 2px solid var(--accent);
		outline-offset: 2px;
	}
	.button input {
		position: absolute;
		inset: 0;
		opacity: 0;
		cursor: pointer;
	}
	.small {
		font-size: 12px;
	}
	.error {
		color: var(--bad);
	}
	.progress {
		display: flex;
		align-items: center;
		gap: 12px;
		margin-top: 14px;
		font-size: 13px;
		flex-wrap: wrap;
	}
	.bar {
		flex: 1 1 200px;
		height: 8px;
		border-radius: 4px;
		background: var(--surface-2);
		overflow: hidden;
	}
	.bar span {
		display: block;
		height: 100%;
		background: var(--accent);
	}
	.summary {
		display: flex;
		flex-wrap: wrap;
		gap: 6px;
		margin: 18px 0 10px;
	}
	.summary button {
		padding: 4px 10px;
		border-radius: 14px;
		font-size: 12px;
	}
	.summary button[aria-pressed='true'] {
		outline: 2px solid var(--accent);
	}
	.rows {
		list-style: none;
		margin: 0;
		padding: 0;
		border: 1px solid var(--border);
		border-radius: var(--radius);
		background: var(--surface);
	}
	.rows li {
		padding: 8px 12px;
		border-bottom: 1px solid var(--border);
		display: flex;
		flex-direction: column;
		gap: 4px;
		font-size: 13px;
		min-width: 0;
	}
	.rows li:last-child {
		border-bottom: none;
	}
	.top {
		display: flex;
		align-items: center;
		gap: 10px;
		min-width: 0;
	}
	.name {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.size {
		flex: none;
		font-variant-numeric: tabular-nums;
	}
	.detail {
		display: flex;
		flex-direction: column;
		gap: 2px;
		padding-inline-start: 4px;
		font-size: 12px;
		min-width: 0;
	}
	.badge,
	.chip {
		flex: none;
		border: none;
		font-weight: 600;
		background: var(--surface-2);
		color: var(--text);
	}
	.badge {
		padding: 2px 8px;
		border-radius: 10px;
		font-size: 11px;
	}
	.have {
		background: var(--accent-soft);
		color: var(--accent);
	}
	.new {
		background: var(--unique-soft);
		color: var(--unique);
	}
	.deleted,
	.had {
		background: var(--dup-soft);
		color: var(--dup-strong);
	}
</style>
