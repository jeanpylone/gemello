<script lang="ts">
	// Ctrl K (⌘K): go to any page, run an action, or find a file or folder.
	import { goto } from '$app/navigation';
	import { api, type SearchHit } from '#lib/api.ts';
	import { bytes } from '#lib/format.ts';
	import { t, type Key } from '#lib/i18n.svelte.ts';

	let { pages }: { pages: { href: string; label: Key }[] } = $props();

	let open = $state(false);
	let q = $state('');
	let sel = $state(0);
	let hits = $state<SearchHit[]>([]);
	let note = $state<string | null>(null);
	let input = $state<HTMLInputElement | null>(null);

	type Item = { group: Key; label: string; hint?: string; run: () => void };

	const actions = (): Item[] => [
		{
			group: 'palette.actions',
			label: t('palette.rescan'),
			run: () => {
				api.rescanFolders().then(() => (note = t('palette.rescan_done')));
			}
		}
	];

	const norm = (s: string) => s.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase();

	const items = $derived.by((): Item[] => {
		const n = norm(q.trim());
		const fixed: Item[] = [
			...pages.map((p) => ({
				group: 'palette.pages' as Key,
				label: t(p.label),
				run: () => goto(p.href)
			})),
			...actions()
		].filter((i) => !n || norm(i.label).includes(n));
		const found: Item[] = hits.map((h) => ({
			group: 'palette.files',
			label: h.name,
			hint: `${h.path}${h.is_dir ? '' : ` · ${bytes(h.size)}`}`,
			run: () => goto(`/files?q=${encodeURIComponent(`"${h.name}"`)}`)
		}));
		const all: Item[] =
			n.length >= 2
				? [
						...fixed,
						...found,
						{
							group: 'palette.files',
							label: t('palette.search_all', { q: q.trim() }),
							run: () => goto(`/files?q=${encodeURIComponent(q.trim())}`)
						}
					]
				: fixed;
		return all;
	});

	// File and folder search, once typing pauses.
	$effect(() => {
		const term = q.trim();
		if (!open || term.length < 2) {
			hits = [];
			return;
		}
		const timer = setTimeout(() => {
			api
				.search(term)
				.then((h) => {
					if (q.trim() === term) hits = h.slice(0, 8);
				})
				.catch(() => (hits = []));
		}, 250);
		return () => clearTimeout(timer);
	});

	$effect(() => {
		void items.length;
		sel = 0;
	});

	export function show() {
		open = true;
		q = '';
		note = null;
		queueMicrotask(() => input?.focus());
	}
	function close() {
		open = false;
	}
	function run(i: Item | undefined) {
		if (!i) return;
		i.run();
		if (i.group !== 'palette.actions') close();
	}

	function onWindowKey(e: KeyboardEvent) {
		if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
			e.preventDefault();
			if (open) close();
			else show();
		}
	}
	function onKey(e: KeyboardEvent) {
		if (e.key === 'Escape') close();
		else if (e.key === 'ArrowDown') {
			e.preventDefault();
			sel = Math.min(items.length - 1, sel + 1);
		} else if (e.key === 'ArrowUp') {
			e.preventDefault();
			sel = Math.max(0, sel - 1);
		} else if (e.key === 'Enter') {
			e.preventDefault();
			run(items[sel]);
		}
	}
</script>

<svelte:window onkeydown={onWindowKey} />

{#if open}
	<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
	<div class="veil" onclick={close}>
		<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
		<div
			class="box"
			role="dialog"
			aria-modal="true"
			aria-label={t('palette.open')}
			tabindex="-1"
			onclick={(e) => e.stopPropagation()}
		>
			<input
				bind:this={input}
				bind:value={q}
				onkeydown={onKey}
				placeholder={t('palette.placeholder')}
				aria-label={t('palette.placeholder')}
				role="combobox"
				aria-expanded="true"
				aria-controls="palette-list"
				aria-activedescendant="palette-{sel}"
			/>
			<ul id="palette-list" role="listbox">
				{#each items as it, i (i)}
					{#if i === 0 || items[i - 1].group !== it.group}
						<li class="group" role="presentation">{t(it.group)}</li>
					{/if}
					<!-- svelte-ignore a11y_click_events_have_key_events -->
					<li
						id="palette-{i}"
						role="option"
						aria-selected={i === sel}
						class={{ on: i === sel }}
						onclick={() => run(it)}
						onmousemove={() => (sel = i)}
					>
						<span>{it.label}</span>
						{#if it.hint}<small>{it.hint}</small>{/if}
					</li>
				{:else}
					<li class="none">{t('palette.no_match')}</li>
				{/each}
			</ul>
			<p class="foot">{note ?? t('palette.hint')}</p>
		</div>
	</div>
{/if}

<style>
	.veil {
		position: fixed;
		inset: 0;
		z-index: 50;
		background: rgb(10 14 20 / 35%);
		display: flex;
		justify-content: center;
		align-items: flex-start;
		padding: 12vh 16px 16px;
	}
	.box {
		width: min(640px, 100%);
		background: var(--surface);
		border: 1px solid var(--border);
		border-radius: 12px;
		box-shadow: 0 20px 50px rgb(0 0 0 / 25%);
		overflow: hidden;
	}
	input {
		width: 100%;
		border: 0;
		border-bottom: 1px solid var(--border);
		border-radius: 0;
		padding: 14px 16px;
		font-size: 16px;
		background: transparent;
	}
	input:focus {
		outline: none;
	}
	ul {
		list-style: none;
		margin: 0;
		padding: 6px;
		max-height: 55vh;
		overflow-y: auto;
	}
	li {
		padding: 8px 10px;
		border-radius: 7px;
		cursor: pointer;
		display: flex;
		flex-direction: column;
	}
	li.on {
		background: var(--accent-soft);
	}
	li small {
		color: var(--muted);
		font-size: 12px;
		font-family: var(--mono);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.group {
		cursor: default;
		font-size: 11.5px;
		font-weight: 600;
		color: var(--muted);
		padding: 10px 10px 4px;
	}
	.none {
		cursor: default;
		color: var(--muted);
	}
	.foot {
		margin: 0;
		padding: 8px 14px;
		border-top: 1px solid var(--border);
		font-size: 12px;
		color: var(--muted);
	}
</style>
