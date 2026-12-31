<script lang="ts">
	import { untrack } from 'svelte';
	import { api, type RenameLine, type RenameRequest } from '#lib/api.ts';
	import { queueWith } from '#lib/ops.ts';
	import { t, type Key } from '#lib/i18n.svelte.ts';

	/** Renames every file of a folder, or those given, from a pattern: the new
	 * names are shown before anything happens. */
	let {
		folder,
		entries,
		onclose,
		ondone
	}: { folder?: number; entries?: number[]; onclose: () => void; ondone: () => void } = $props();

	let pattern = $state('{name}');
	let find = $state('');
	let replace = $state('');
	let start = $state(1);
	let order = $state<'name' | 'date'>('name');
	let letters = $state<'keep' | 'lower' | 'upper'>('keep');
	/** Left as they are, by entry. */
	let out = $state<Record<number, string>>({});

	const request = $derived<RenameRequest>({
		folder,
		entries,
		except: Object.keys(out).map(Number),
		pattern,
		find,
		replace,
		start: Math.max(0, Math.round(start || 0)),
		order,
		case: letters
	});
	let lines = $state<RenameLine[] | null>(null);
	let error = $state<string | null>(null);
	$effect(() => {
		const r = request;
		let late = false;
		const timer = setTimeout(
			async () => {
				try {
					const l = await api.renamePreview(r);
					if (late) return;
					lines = l;
					error = null;
				} catch (e) {
					if (!late) error = (e as Error).message;
				}
			},
			untrack(() => lines) ? 200 : 0
		);
		return () => {
			late = true;
			clearTimeout(timer);
		};
	});
	const changes = $derived(
		error ? 0 : (lines?.filter((l) => l.from !== l.to && !l.invalid).length ?? 0)
	);
	const SHOWN = 300;
	const FIELDS = [
		'name',
		'n',
		'date',
		'time',
		'folder',
		'camera',
		'artist',
		'album',
		'track',
		'title'
	];

	let box = $state<HTMLInputElement>();
	function insert(field: string) {
		const at = box?.selectionStart ?? pattern.length;
		const end = box?.selectionEnd ?? at;
		pattern = `${pattern.slice(0, at)}{${field}}${pattern.slice(end)}`;
		const caret = at + field.length + 2;
		requestAnimationFrame(() => {
			box?.focus();
			box?.setSelectionRange(caret, caret);
		});
	}
	function toggle(id: number, name: string) {
		const next = { ...out };
		if (id in next) delete next[id];
		else next[id] = name;
		out = next;
	}
	function run() {
		if (!changes) return;
		const r = $state.snapshot(request);
		dialog?.close();
		queueWith(() => api.rename(r), ondone);
	}
	let dialog = $state<HTMLDialogElement>();
	$effect(() => dialog?.showModal());
</script>

<dialog bind:this={dialog} {onclose}>
	<header>
		<h2>{t('rename.title')}</h2>
		<button type="button" onclick={() => dialog?.close()}>{t('common.close')}</button>
	</header>
	<form
		onsubmit={(e) => {
			e.preventDefault();
			run();
		}}
	>
		<label class="wide">
			<span>{t('ops.new_name')}</span>
			<input bind:this={box} bind:value={pattern} class="mono" spellcheck="false" dir="ltr" />
		</label>
		<div class="fields">
			{#each FIELDS as f (f)}
				<button type="button" onclick={() => insert(f)}>{t(`rename.f.${f}` as Key)}</button>
			{/each}
		</div>
		<p class="muted">{t('rename.hint')}</p>
		<div class="opts">
			<label><span>{t('rename.find')}</span><input bind:value={find} /></label>
			<label><span>{t('rename.with')}</span><input bind:value={replace} /></label>
			<label
				><span>{t('rename.start')}</span><input type="number" min="0" bind:value={start} /></label
			>
			<label
				><span>{t('rename.order')}</span>
				<select bind:value={order}>
					<option value="name">{t('files.sort.name')}</option>
					<option value="date">{t('files.sort.date')}</option>
				</select></label
			>
			<label
				><span>{t('rename.case')}</span>
				<select bind:value={letters}>
					<option value="keep">{t('rename.case.keep')}</option>
					<option value="lower">{t('rename.case.lower')}</option>
					<option value="upper">{t('rename.case.upper')}</option>
				</select></label
			>
		</div>
		{#if error}<p class="error" role="alert">{error}</p>{/if}
		<ul class={{ stale: error }}>
			{#each (lines ?? []).slice(0, SHOWN) as l (l.entry_id)}
				<li class={{ same: l.from === l.to }}>
					<label>
						<input type="checkbox" checked onchange={() => toggle(l.entry_id, l.from)} />
						<bdi class="from">{l.from}</bdi>
						<span class="arrow" aria-hidden="true">→</span>
						{#if l.invalid}<span class="error">{t('rename.invalid')}</span>{:else}<bdi class="to"
								>{l.to}</bdi
							>{/if}
					</label>
				</li>
			{:else}
				{#if !lines && !error}<li class="muted">{t('common.loading')}</li>{/if}
			{/each}
			{#if lines && lines.length > SHOWN}
				<li class="muted">… {t('home.files', { n: lines.length - SHOWN })}</li>
			{/if}
			{#each Object.entries(out) as [id, name] (id)}
				<li class="same">
					<label>
						<input type="checkbox" checked={false} onchange={() => toggle(Number(id), name)} />
						<bdi class="from">{name}</bdi>
					</label>
				</li>
			{/each}
		</ul>
		<footer>
			<button type="submit" class="go" disabled={!changes}
				>{changes ? t('rename.go', { n: changes }) : t('rename.none')}</button
			>
		</footer>
	</form>
</dialog>

<style>
	dialog {
		width: min(900px, calc(100% - 32px));
		max-height: calc(100vh - 40px);
		padding: 18px 20px 0;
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
		margin-bottom: 12px;
	}
	h2 {
		margin: 0;
		font-size: 18px;
	}
	.muted {
		color: var(--muted);
		font-size: 13px;
	}
	.error {
		color: var(--bad);
	}
	form > label,
	.opts label {
		display: flex;
		flex-direction: column;
		gap: 3px;
		font-size: 13px;
	}
	.opts label span,
	.wide span {
		color: var(--muted);
	}
	.wide input {
		font-size: 15px;
	}
	.mono {
		font-family: var(--mono);
	}
	.fields {
		display: flex;
		flex-wrap: wrap;
		gap: 6px;
		margin-top: 8px;
	}
	.fields button {
		padding: 2px 10px;
		border-radius: 12px;
		font-size: 12.5px;
	}
	.opts {
		display: flex;
		flex-wrap: wrap;
		gap: 10px;
	}
	.opts input {
		width: 11em;
	}
	.opts input[type='number'] {
		width: 6em;
	}
	ul {
		list-style: none;
		margin: 14px 0 0;
		padding: 0;
		font-size: 13px;
	}
	ul.stale {
		opacity: 0.5;
	}
	li + li {
		border-top: 1px solid var(--border);
	}
	li label {
		display: grid;
		grid-template-columns: auto minmax(0, 1fr) auto minmax(0, 1fr);
		gap: 8px;
		padding: 5px 0;
		align-items: baseline;
	}
	li bdi {
		overflow-wrap: anywhere;
	}
	.from,
	.arrow {
		color: var(--muted);
	}
	.to {
		font-weight: 600;
	}
	.same .to {
		font-weight: 400;
		color: var(--muted);
	}
	footer {
		position: sticky;
		bottom: 0;
		padding: 12px 0;
		background: var(--surface);
	}
	button.go:not(:disabled) {
		background: var(--accent);
		border-color: var(--accent);
		color: #fff;
	}
</style>
