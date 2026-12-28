<script lang="ts">
	import { api, type Tag, type Tagged } from '#lib/api.ts';
	import { toast } from '#lib/cart.svelte.ts';
	import { bytes } from '#lib/format.ts';
	import { t } from '#lib/i18n.svelte.ts';
	import { COLORS, tags } from '#lib/tags.svelte.ts';
	import PathLabel from '#lib/components/PathLabel.svelte';
	import { page } from '$app/state';

	// A tag chosen from elsewhere (the explorer's side bar): ?tag=ID.
	let chosen = $state<number | null>(Number(page.url.searchParams.get('tag')) || null);
	let items = $state<Tagged | null>(null);
	let name = $state('');
	let color = $state(COLORS[0]);
	let editing = $state<{ id: number; name: string; color: string } | null>(null);

	$effect(() => void tags.load(true));
	$effect(() => {
		items = null;
		if (chosen !== null) void reload(chosen);
	});
	async function reload(id: number) {
		try {
			items = await api.tagItems(id);
		} catch (e) {
			toast((e as Error).message, true);
		}
	}
	const tag = $derived(chosen === null ? undefined : tags.byId(chosen));

	async function run(f: () => Promise<unknown>) {
		try {
			await f();
			await tags.load(true);
			if (chosen !== null) await reload(chosen);
		} catch (e) {
			toast((e as Error).message, true);
		}
	}
	function create(e: Event) {
		e.preventDefault();
		if (!name.trim()) return;
		void run(async () => {
			const { id } = await api.tagCreate(name.trim(), color);
			name = '';
			chosen = id;
		});
	}
	function save(e: Event) {
		e.preventDefault();
		const x = editing;
		if (!x) return;
		void run(() => api.tagUpdate(x.id, x.name, x.color)).then(() => (editing = null));
	}
	function remove(x: Tag) {
		if (!confirm(t('tags.delete_confirm', { name: tags.label(x) }))) return;
		void run(() => api.tagDelete(x.id)).then(() => (chosen = null));
	}
</script>

<svelte:head><title>{t('tags.title')} · Gemello</title></svelte:head>

<h1>{t('tags.title')}</h1>
<p class="sub">{t('tags.intro')}</p>

<div class="layout">
	<div class="card list">
		{#each tags.list as x (x.id)}
			<button class={['tag', chosen === x.id && 'on']} onclick={() => (chosen = x.id)}>
				<span class="dot" style:background={tags.color(x)}></span>
				<span class="grow">
					<b>{x.builtin === 'protected' ? '🛡 ' : ''}{tags.label(x)}</b>
					{#if x.builtin}<span class="muted small"
							>{t(x.builtin === 'protected' ? 'tag.protected_hint' : 'tag.keep_hint')}</span
						>{/if}
				</span>
				<span class="muted small num"
					>{t('tags.contents', { n: x.contents })} · {t('tags.folders', {
						n: x.folders
					})}</span
				>
			</button>
		{/each}
		<form class="new" onsubmit={create}>
			<input type="color" bind:value={color} aria-label={t('tags.color')} />
			<input type="text" bind:value={name} maxlength="60" placeholder={t('tags.new')} />
			<button type="submit" disabled={!name.trim()}>{t('tags.create')}</button>
		</form>
	</div>

	{#if tag}
		<div class="card items">
			<div class="head">
				{#if editing && editing.id === tag.id}
					<form class="edit" onsubmit={save}>
						<input type="color" bind:value={editing.color} aria-label={t('tags.color')} />
						{#if !tag.builtin}<input type="text" bind:value={editing.name} maxlength="60" />{/if}
						<button type="submit" class="primary">{t('tags.save')}</button>
						<button type="button" onclick={() => (editing = null)}>{t('tags.cancel')}</button>
					</form>
				{:else}
					<h2><span class="dot" style:background={tags.color(tag)}></span> {tags.label(tag)}</h2>
					<span class="grow"></span>
					<button onclick={() => (editing = { id: tag.id, name: tag.name, color: tags.color(tag) })}
						>{t(tag.builtin ? 'tags.recolor' : 'tags.rename')}</button
					>
					{#if !tag.builtin}<button onclick={() => remove(tag)}>{t('tags.delete')}</button>{/if}
				{/if}
			</div>
			{#if items === null}
				<p class="muted">{t('common.loading')}</p>
			{:else if items.folders.length === 0 && items.files.length === 0}
				<p class="muted">{t('tags.empty')}</p>
			{:else}
				{#each items.folders as f (f.entry_id)}
					<div class="item">
						<span aria-hidden="true">📁</span>
						<span class="grow"><PathLabel path={f.path} online={f.online} /></span>
						<button
							class="link"
							onclick={() => run(() => api.tagApply(tag.id, [f.entry_id], false))}
							>{t('tags.untag')}</button
						>
					</div>
				{/each}
				{#each items.files as f (f.hash)}
					<div class="item">
						<span aria-hidden="true">📄</span>
						<span class="grow">
							{#if f.path}<PathLabel path={f.path} online />{:else}<span class="muted"
									>{t('tags.gone')}</span
								>{/if}
						</span>
						{#if f.copies > 1}<span class="badge dup">{t('tags.copies', { n: f.copies })}</span
							>{/if}
						<span class="num muted small">{bytes(f.size)}</span>
						<button class="link" onclick={() => run(() => api.untagContent(tag.id, f.hash))}
							>{t('tags.untag')}</button
						>
					</div>
				{/each}
				{#if items.more > 0}<p class="muted small">{t('tags.more', { n: items.more })}</p>{/if}
			{/if}
			<p class="muted small">{t('tags.where')}</p>
		</div>
	{/if}
</div>

<style>
	.layout {
		display: grid;
		grid-template-columns: minmax(260px, 360px) minmax(0, 1fr);
		gap: 16px;
		align-items: start;
	}
	.list,
	.items {
		padding: 8px;
		display: flex;
		flex-direction: column;
		gap: 2px;
	}
	.tag {
		display: flex;
		align-items: center;
		gap: 10px;
		padding: 8px 10px;
		border: none;
		background: none;
		text-align: start;
		border-radius: 6px;
	}
	.tag:hover,
	.tag.on {
		background: var(--surface-2);
	}
	.grow {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
	}
	.dot {
		display: inline-block;
		width: 12px;
		height: 12px;
		border-radius: 50%;
		flex: none;
	}
	.small {
		font-size: 12px;
	}
	.new,
	.edit {
		display: flex;
		gap: 6px;
		padding: 8px 4px 4px;
		border-top: 1px solid var(--border);
	}
	.edit {
		border: none;
		padding: 0;
		flex: 1;
	}
	.new input[type='text'],
	.edit input[type='text'] {
		flex: 1;
		min-width: 0;
	}
	input[type='color'] {
		width: 32px;
		padding: 0;
		border: none;
		background: none;
	}
	.head {
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 4px 6px 10px;
	}
	.head h2 {
		margin: 0;
		font-size: 18px;
		display: flex;
		align-items: center;
		gap: 8px;
	}
	.item {
		display: flex;
		align-items: center;
		gap: 10px;
		padding: 5px 6px;
		border-bottom: 1px solid var(--border);
		min-width: 0;
	}
	@media (max-width: 800px) {
		.layout {
			grid-template-columns: 1fr;
		}
	}
</style>
