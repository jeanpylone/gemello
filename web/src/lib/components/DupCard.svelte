<script lang="ts">
	import type { DupGroup } from '#lib/api.ts';
	import { bytes } from '#lib/format.ts';
	import PathLabel from './PathLabel.svelte';

	let { group }: { group: DupGroup } = $props();
</script>

<article class="card">
	<div class="head">
		<span class="badge dup num">{bytes(group.reclaimable)} reclaimable</span>
		<span class="meta num">{group.files.length} copies × {bytes(group.size)}</span>
	</div>
	<ul>
		{#each group.files as f (f.entry_id)}
			<li>
				<PathLabel path={f.path} online={f.online} />
				{#if f.hardlink}<span class="badge" title="Shares its data with another copy"
						>hard link</span
					>{/if}
				{#if f.remote}<span class="badge acc">remote</span>{:else if !f.online}<span class="badge"
						>offline</span
					>{/if}
			</li>
		{/each}
	</ul>
</article>

<style>
	.head {
		display: flex;
		align-items: center;
		gap: 8px;
		margin-bottom: 10px;
	}
	.meta {
		color: var(--muted);
		font-size: 13px;
		margin-left: auto;
	}
	ul {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 4px;
	}
	li {
		display: flex;
		align-items: center;
		gap: 8px;
		min-width: 0;
	}
	li :global(.path) {
		flex: 1;
		min-width: 0;
	}
</style>
