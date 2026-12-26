<script lang="ts">
	import { api, type TagOn } from '#lib/api.ts';
	import { toast } from '#lib/cart.svelte.ts';
	import { t } from '#lib/i18n.svelte.ts';
	import { COLORS, tags } from '#lib/tags.svelte.ts';
	import TagChips from './TagChips.svelte';

	/**
	 * The tags of some files and folders, and a menu to change them. A file's
	 * tag is on its content: every copy of it. `on`: the tags of the first
	 * entry, when the page has them already.
	 */
	let {
		entries,
		on = $bindable(null),
		chips = true,
		startOpen = false,
		onchange = undefined,
		onclose = undefined
	}: {
		entries: number[];
		on?: TagOn[] | null;
		chips?: boolean;
		/** Opened at once (from another menu). */
		startOpen?: boolean;
		onchange?: (on: TagOn[]) => void;
		onclose?: () => void;
	} = $props();

	// svelte-ignore state_referenced_locally
	let open = $state(startOpen);
	let box = $state<HTMLElement | null>(null);
	$effect(() => {
		if (startOpen) box?.querySelector<HTMLElement>('.pop input')?.focus();
	});
	function close() {
		open = false;
		onclose?.();
	}
	let busy = $state(false);
	let name = $state('');
	let color = $state(COLORS[0]);

	$effect(() => void tags.load());
	async function refresh() {
		if (!entries.length) return;
		const m = await api.tagsOf([entries[0]]);
		on = m[String(entries[0])] ?? [];
		onchange?.(on);
	}
	$effect(() => {
		if (on === null && entries.length) void refresh().catch(() => {});
	});

	const own = (id: number) => !!on?.some((o) => o.tag === id && !o.inherited);
	const fromAbove = (id: number) => !!on?.some((o) => o.tag === id && o.inherited);

	async function toggle(id: number, value: boolean) {
		busy = true;
		try {
			const r = await api.tagApply(id, entries, value);
			if (r.unreadable) toast(t('tags.unreadable', { n: r.unreadable }), true);
			await refresh();
			void tags.load(true);
		} catch (e) {
			toast((e as Error).message, true);
		}
		busy = false;
	}
	async function create(e: Event) {
		e.preventDefault();
		if (!name.trim()) return;
		busy = true;
		try {
			const { id } = await api.tagCreate(name.trim(), color);
			name = '';
			color = COLORS[(COLORS.indexOf(color) + 1) % COLORS.length];
			await tags.load(true);
			busy = false;
			await toggle(id, true);
		} catch (err) {
			toast((err as Error).message, true);
			busy = false;
		}
	}
</script>

<span
	class="picker"
	bind:this={box}
	onfocusout={(e) => {
		if (!e.currentTarget.contains(e.relatedTarget as Node | null)) close();
	}}
>
	{#if chips && on}<TagChips {on} />{/if}
	<button
		type="button"
		class="add"
		aria-haspopup="true"
		aria-expanded={open}
		title={t('tags.button')}
		onclick={() => (open ? close() : (open = true))}
		>🏷 {chips && on?.length ? '' : t('tags.button')}</button
	>
	{#if open}
		<!-- svelte-ignore a11y_no_static_element_interactions -->
		<div class="pop" onkeydown={(e) => e.key === 'Escape' && close()}>
			{#each tags.list as tag (tag.id)}
				<label class={['line', fromAbove(tag.id) && !own(tag.id) && 'inh']}>
					<input
						type="checkbox"
						checked={own(tag.id) || fromAbove(tag.id)}
						disabled={busy || (fromAbove(tag.id) && !own(tag.id))}
						onchange={(e) => toggle(tag.id, e.currentTarget.checked)}
					/>
					<span class="dot" style:background={tags.color(tag)}></span>
					<span class="lname">{tags.label(tag)}</span>
					{#if tag.builtin}<span class="muted hint"
							>{t(tag.builtin === 'protected' ? 'tag.protected_hint' : 'tag.keep_hint')}</span
						>{/if}
					{#if fromAbove(tag.id) && !own(tag.id)}<span class="muted hint"
							>{t('tags.inherited')}</span
						>{/if}
				</label>
			{/each}
			<form class="new" onsubmit={create}>
				<input
					type="color"
					bind:value={color}
					title={t('tags.color')}
					aria-label={t('tags.color')}
				/>
				<input
					type="text"
					bind:value={name}
					maxlength="60"
					placeholder={t('tags.new')}
					aria-label={t('tags.new')}
				/>
				<button type="submit" disabled={busy || !name.trim()}>{t('tags.create')}</button>
			</form>
			<a class="manage" href="/tags">{t('tags.manage')}</a>
		</div>
	{/if}
</span>

<style>
	.picker {
		position: relative;
		display: inline-flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 4px;
	}
	.add {
		padding: 0 8px;
		min-height: 22px;
		font-size: 12px;
		border-radius: 999px;
	}
	.pop {
		position: absolute;
		top: calc(100% + 4px);
		inset-inline-start: 0;
		z-index: 40;
		width: 340px;
		max-height: 60vh;
		overflow: auto;
		padding: 8px;
		background: var(--surface);
		border: 1px solid var(--border);
		border-radius: 8px;
		box-shadow: var(--shadow);
		display: flex;
		flex-direction: column;
		gap: 2px;
		font-weight: normal;
		text-align: start;
	}
	.line {
		display: grid;
		grid-template-columns: auto auto 1fr;
		align-items: center;
		gap: 2px 8px;
		padding: 4px 6px;
		border-radius: 6px;
		cursor: pointer;
	}
	.line:hover {
		background: var(--surface-2);
	}
	.line .hint {
		grid-column: 3;
		font-size: 11.5px;
	}
	.line.inh .lname {
		font-style: italic;
	}
	.dot {
		width: 10px;
		height: 10px;
		border-radius: 50%;
	}
	.new {
		display: flex;
		gap: 6px;
		margin-top: 6px;
		padding-top: 8px;
		border-top: 1px solid var(--border);
	}
	.new input[type='text'] {
		flex: 1;
		min-width: 0;
	}
	.new input[type='color'] {
		width: 32px;
		padding: 0;
		border: none;
		background: none;
	}
	.manage {
		margin-top: 6px;
		font-size: 12px;
	}
</style>
