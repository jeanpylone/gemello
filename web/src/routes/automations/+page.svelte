<script lang="ts">
	import { api, type Rule, type RuleView, type SortBy } from '#lib/api.ts';
	import { count } from '#lib/format.ts';
	import { locale, t, type Key } from '#lib/i18n.svelte.ts';
	import { toast } from '#lib/cart.svelte.ts';
	import { tags } from '#lib/tags.svelte.ts';
	import FolderChooser from '#lib/components/FolderChooser.svelte';
	import PathLabel from '#lib/components/PathLabel.svelte';

	let list = $state<RuleView[] | null>(null);
	let failed = $state<string | null>(null);
	async function load() {
		try {
			list = await api.rules();
		} catch (e) {
			failed = (e as Error).message;
		}
	}
	load();
	$effect(() => void tags.load());

	// The rule being written.
	type Draft = {
		id: number;
		name: string;
		enabled: boolean;
		under: number | null;
		underPath: string | null;
		query: string;
		do: 'move' | 'copy' | 'tag';
		to: number | null;
		toPath: string | null;
		sort: SortBy;
		tag: number | null;
		auto: boolean;
	};
	const blank = (): Draft => ({
		id: 0,
		name: '',
		enabled: true,
		under: null,
		underPath: null,
		query: '',
		do: 'move',
		to: null,
		toPath: null,
		sort: 'none',
		tag: null,
		auto: false
	});
	let draft = $state<Draft | null>(null);
	let picking = $state<'under' | 'to' | null>(null);
	let matches = $state<number | null>(null);
	let saving = $state(false);

	const TEMPLATES: { key: string; d: Partial<Draft> }[] = [
		{ key: 'sort_photos', d: { query: 'type:image', do: 'move', sort: 'month' } },
		{ key: 'backup', d: { query: 'type:image,video backup:no', do: 'copy', sort: 'year' } },
		{ key: 'tag_big', d: { query: 'size>1G', do: 'tag' } }
	];
	function start(d: Partial<Draft> = {}, key?: string) {
		draft = {
			...blank(),
			...d,
			name: key ? t(`auto.template.${key}` as Key) : (d.name ?? '')
		};
	}
	function edit(r: RuleView) {
		draft = {
			...blank(),
			id: r.id,
			name: r.name,
			enabled: r.enabled,
			under: r.under ?? null,
			underPath: r.under_path ?? null,
			query: r.query,
			do: r.action.do,
			to: r.action.do === 'tag' ? null : r.action.to,
			toPath: r.to_path ?? null,
			sort: r.action.do === 'tag' ? 'none' : r.action.sort,
			tag: r.action.do === 'tag' ? r.action.tag : null,
			auto: r.auto
		};
	}

	// How many items match now.
	let timer: ReturnType<typeof setTimeout> | undefined;
	$effect(() => {
		const d = draft;
		if (!d) return;
		const q = d.query.trim() || 'is:file';
		const under = d.under ?? undefined;
		if (!d.query.trim() && under === undefined) {
			matches = null;
			return;
		}
		clearTimeout(timer);
		timer = setTimeout(() => {
			api
				.findCount(q, under)
				.then((c) => (matches = c.items))
				.catch(() => (matches = null));
		}, 300);
	});

	const ready = $derived(
		!!draft &&
			draft.name.trim() !== '' &&
			(draft.query.trim() !== '' || draft.under !== null) &&
			(draft.do === 'tag' ? draft.tag !== null : draft.to !== null)
	);
	async function save() {
		if (!draft || !ready) return;
		const d = draft;
		const rule: Rule = {
			id: d.id,
			name: d.name.trim(),
			enabled: d.enabled,
			under: d.under,
			query: d.query.trim(),
			action: d.do === 'tag' ? { do: 'tag', tag: d.tag! } : { do: d.do, to: d.to!, sort: d.sort },
			auto: d.auto
		};
		saving = true;
		try {
			await api.saveRule(rule);
			toast(t('auto.saved'));
			draft = null;
			await load();
		} catch (e) {
			toast((e as Error).message, true);
		} finally {
			saving = false;
		}
	}
	async function run(r: RuleView) {
		try {
			const n = await api.runRule(r.id);
			toast(n ? t('auto.ran', { n }) : t('auto.ran_none'));
			await load();
		} catch (e) {
			toast((e as Error).message, true);
		}
	}
	async function toggle(r: RuleView) {
		const { last_run: _l, handled: _h, under_path: _u, to_path: _t, ...rule } = r;
		try {
			await api.saveRule({ ...rule, enabled: !r.enabled });
			await load();
		} catch (e) {
			toast((e as Error).message, true);
		}
	}
	async function remove(r: RuleView) {
		if (!confirm(t('auto.delete_confirm', { name: r.name }))) return;
		await api.deleteRule(r.id).catch((e: Error) => toast(e.message, true));
		await load();
	}
	const when = (s: number) =>
		new Date(s * 1000).toLocaleString(locale(), {
			day: 'numeric',
			month: 'short',
			hour: '2-digit',
			minute: '2-digit'
		});
	const tagName = (id: number) => {
		const tg = tags.list.find((x) => x.id === id);
		return tg ? tags.label(tg) : '?';
	};
</script>

<h1>{t('auto.title')}</h1>
<p class="sub">{t('auto.intro')}</p>
{#if failed}<p class="error">{failed}</p>{/if}

{#if draft}
	<form
		class="card editor"
		onsubmit={(e) => {
			e.preventDefault();
			save();
		}}
	>
		<h2>{draft.id ? t('auto.edit') : t('auto.new')}</h2>
		<label class="field">
			<span>{t('auto.name')}</span>
			<input bind:value={draft.name} required />
		</label>
		<div class="field">
			<span>{t('auto.where')}</span>
			<div class="row">
				{#if draft.underPath}
					<PathLabel path={draft.underPath} reveal={false} />
					<button
						type="button"
						class="link"
						onclick={() => draft && ((draft.under = null), (draft.underPath = null))}
						>{t('auto.anywhere')}</button
					>
				{:else}
					<span class="muted">{t('auto.anywhere')}</span>
				{/if}
				<button type="button" onclick={() => (picking = 'under')}>{t('auto.choose')}…</button>
			</div>
		</div>
		<label class="field">
			<span>{t('auto.criteria')}</span>
			<input bind:value={draft.query} class="mono" placeholder="type:image size>1M" />
			<small class="muted"
				>{matches === null
					? t('auto.criteria_hint')
					: t('auto.matches', { n: count(matches) })}</small
			>
		</label>
		<div class="field">
			<span>{t('auto.then')}</span>
			<div class="row">
				<select bind:value={draft.do}>
					<option value="move">{t('auto.do.move')}</option>
					<option value="copy">{t('auto.do.copy')}</option>
					<option value="tag">{t('auto.do.tag')}</option>
				</select>
				{#if draft.do === 'tag'}
					<select bind:value={draft.tag}>
						<option value={null} disabled>{t('auto.pick_tag')}</option>
						{#each tags.list as tg (tg.id)}
							<option value={tg.id}>{tags.label(tg)}</option>
						{/each}
					</select>
				{:else}
					{#if draft.toPath}<PathLabel path={draft.toPath} reveal={false} />{/if}
					<button type="button" onclick={() => (picking = 'to')}
						>{draft.toPath ? t('auto.change') : t('auto.choose_dest')}…</button
					>
					<select bind:value={draft.sort} aria-label={t('auto.sort')}>
						<option value="none">{t('auto.sort.none')}</option>
						<option value="year">{t('auto.sort.year')}</option>
						<option value="month">{t('auto.sort.month')}</option>
					</select>
				{/if}
			</div>
		</div>
		<fieldset class="field">
			<legend>{t('auto.mode')}</legend>
			<label><input type="radio" bind:group={draft.auto} value={false} /> {t('auto.propose')}</label
			>
			<label><input type="radio" bind:group={draft.auto} value={true} /> {t('auto.auto')}</label>
		</fieldset>
		<div class="buttons">
			<button type="submit" class="primary" disabled={!ready || saving}>{t('auto.save')}</button>
			<button type="button" onclick={() => (draft = null)}>{t('common.cancel')}</button>
		</div>
	</form>
{:else}
	<div class="start">
		<button class="primary" onclick={() => start()}>+ {t('auto.new')}</button>
		{#each TEMPLATES as tp (tp.key)}
			<button onclick={() => start(tp.d, tp.key)}>{t(`auto.template.${tp.key}` as Key)}</button>
		{/each}
	</div>
{/if}

{#if picking && draft}
	<FolderChooser
		title={picking === 'under' ? t('auto.choose') : t('auto.choose_dest')}
		action={t('auto.this_folder')}
		start={picking === 'under' ? draft.under : draft.to}
		onpick={(id, path) => {
			if (!draft) return;
			if (picking === 'under') {
				draft.under = id;
				draft.underPath = path;
			} else {
				draft.to = id;
				draft.toPath = path;
			}
		}}
		onclose={() => (picking = null)}
	/>
{/if}

<section>
	{#if list === null}
		<p class="muted">{t('common.loading')}</p>
	{:else if list.length === 0}
		<p class="muted">{t('auto.none')}</p>
	{:else}
		<ul>
			{#each list as r (r.id)}
				<li class={['card', { off: !r.enabled }]}>
					<div class="head">
						<b>{r.name}</b>
						<span class={['mode', { auto: r.auto }]}
							>{r.auto ? t('auto.auto_short') : t('auto.propose_short')}</span
						>
						<span class="grow"></span>
						<label class="switch"
							><input type="checkbox" checked={r.enabled} onchange={() => toggle(r)} />
							{t('auto.enabled')}</label
						>
					</div>
					<p class="what">
						{#if r.under_path}{t('auto.in')}
							<PathLabel path={r.under_path} reveal={false} />{:else}{t('auto.everywhere')}{/if}
						{#if r.query}· <code>{r.query}</code>{/if}
						→ {t(`auto.do.${r.action.do}` as Key)}
						{#if r.action.do === 'tag'}« {tagName(r.action.tag)} »{:else if r.to_path}<PathLabel
								path={r.to_path}
								reveal={false}
							/>{#if r.action.sort !== 'none'}<small class="muted">
									/ {t(`auto.sort.${r.action.sort}` as Key)}</small
								>{/if}{/if}
					</p>
					<p class="muted small">
						{t('auto.handled', { n: count(r.handled) })}{#if r.last_run}
							· {t('auto.last_run', { when: when(r.last_run) })}{/if}
					</p>
					<div class="buttons">
						<button onclick={() => run(r)}>{t('auto.run')}</button>
						<button onclick={() => edit(r)}>{t('auto.edit')}</button>
						<button class="danger" onclick={() => remove(r)}>{t('auto.delete')}</button>
					</div>
				</li>
			{/each}
		</ul>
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
	.sub {
		margin: 4px 0 16px;
		color: var(--muted);
		max-width: 75ch;
	}
	.error {
		color: var(--bad);
	}
	.start {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
	}
	.card {
		padding: 14px 16px;
		border: 1px solid var(--border);
		border-radius: var(--radius);
		background: var(--surface);
	}
	.editor {
		display: flex;
		flex-direction: column;
		gap: 12px;
		max-width: 760px;
	}
	.field {
		display: flex;
		flex-direction: column;
		gap: 4px;
		font-size: 13px;
		border: none;
		padding: 0;
		margin: 0;
	}
	.field > span,
	legend {
		font-weight: 600;
		font-size: 12px;
		color: var(--muted);
		padding: 0;
	}
	fieldset label {
		display: flex;
		gap: 6px;
		align-items: center;
	}
	.row {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
		min-width: 0;
	}
	.link {
		border: none;
		background: none;
		color: var(--accent);
		padding: 0;
		cursor: pointer;
	}
	.buttons {
		display: flex;
		gap: 8px;
		flex-wrap: wrap;
	}
	.primary {
		background: var(--accent);
		border-color: var(--accent);
		color: #fff;
	}
	.danger {
		color: var(--bad);
	}
	section {
		margin-top: 20px;
	}
	ul {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: 8px;
	}
	li.card {
		display: flex;
		flex-direction: column;
		gap: 6px;
		font-size: 13px;
	}
	li.off {
		opacity: 0.6;
	}
	.head {
		display: flex;
		align-items: center;
		gap: 8px;
		flex-wrap: wrap;
	}
	.grow {
		flex: 1;
	}
	.mode {
		padding: 1px 8px;
		border-radius: 10px;
		background: var(--surface-2);
		font-size: 11px;
	}
	.mode.auto {
		background: var(--accent-soft);
		color: var(--accent);
	}
	.switch {
		display: flex;
		gap: 6px;
		align-items: center;
	}
	.what {
		margin: 0;
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 4px 6px;
	}
	.small {
		margin: 0;
		font-size: 12px;
	}
</style>
