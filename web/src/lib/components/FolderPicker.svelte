<script lang="ts">
	// Picks an indexed folder by typing part of its name.
	import { api, type SearchHit } from '#lib/api.ts';
	import { t } from '#lib/i18n.svelte.ts';

	let {
		value = $bindable(null),
		id
	}: { value: { entry_id: number; path: string } | null; id?: string } = $props();

	let q = $state('');
	let hits = $state<SearchHit[]>([]);
	let open = $state(false);
	let timer: ReturnType<typeof setTimeout> | undefined;

	function type(v: string) {
		q = v;
		clearTimeout(timer);
		if (v.trim().length < 2) {
			hits = [];
			return;
		}
		timer = setTimeout(async () => {
			const all = await api.search(v.trim()).catch(() => []);
			hits = all.filter((h) => h.is_dir).slice(0, 8);
			open = true;
		}, 200);
	}
	function pick(h: SearchHit) {
		value = { entry_id: h.entry_id, path: h.path };
		open = false;
		q = '';
		hits = [];
	}
</script>

<div class="picker">
	{#if value}
		<div class="chosen">
			<code>{value.path}</code>
			<button class="link" onclick={() => (value = null)}>×</button>
		</div>
	{:else}
		<input
			{id}
			type="search"
			placeholder={t('rules.pick')}
			value={q}
			oninput={(e) => type(e.currentTarget.value)}
			onfocus={() => (open = hits.length > 0)}
		/>
		{#if open && q.trim().length >= 2}
			<ul class="hits">
				{#each hits as h (h.entry_id)}
					<li><button onclick={() => pick(h)}><code>{h.path}</code></button></li>
				{:else}
					<li class="none">{t('rules.no_match')}</li>
				{/each}
			</ul>
		{/if}
	{/if}
</div>

<style>
	.picker {
		position: relative;
		min-width: 0;
	}
	input {
		width: 100%;
	}
	.chosen {
		display: flex;
		align-items: center;
		gap: 6px;
		min-width: 0;
	}
	.chosen code {
		overflow-wrap: anywhere;
	}
	.link {
		background: none;
		border: 0;
		color: var(--muted);
		cursor: pointer;
		font-size: 16px;
	}
	.hits {
		position: absolute;
		inset-inline: 0;
		top: calc(100% + 4px);
		z-index: 20;
		list-style: none;
		margin: 0;
		padding: 4px;
		background: var(--surface);
		border: 1px solid var(--border);
		border-radius: 8px;
		box-shadow: 0 8px 24px rgb(0 0 0 / 14%);
		max-height: 300px;
		overflow: auto;
	}
	.hits button {
		width: 100%;
		text-align: start;
		background: none;
		border: 0;
		padding: 6px 8px;
		border-radius: 6px;
		cursor: pointer;
		font-size: 12.5px;
	}
	.hits button:hover {
		background: var(--surface-2);
	}
	.none {
		padding: 6px 8px;
		color: var(--muted);
		font-size: 13px;
	}
</style>
