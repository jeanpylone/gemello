<script lang="ts">
	import type { Inclusion } from '#lib/api.ts';
	import { bytes, count, percent } from '#lib/format.ts';
	import PathLabel from './PathLabel.svelte';

	let { inc }: { inc: Inclusion } = $props();
</script>

<article class="card">
	<div class="head">
		<span class="badge dup num">{bytes(inc.reclaimable)} reclaimable</span>
		<span class={['badge', { acc: inc.kind === 'contained' }]}>
			{inc.kind === 'contained' ? 'Contained in another folder' : 'Copied elsewhere, scattered'}
		</span>
		<span class="meta num">{count(inc.files)} files · {bytes(inc.bytes)}</span>
	</div>
	<div class="row">
		<span class="tag">folder</span>
		<PathLabel path={inc.dir.path} online={inc.dir.online} />
		{#if inc.dir.remote}<span class="badge acc">remote</span>{/if}
	</div>
	{#if inc.container}
		<div class="row">
			<span class="tag in">⊂ inside</span>
			<PathLabel path={inc.container.path} online={inc.container.online} />
			<span class="meta num"
				>{count(inc.container_files)} files · {percent(inc.bytes, inc.container_bytes)} of it</span
			>
		</div>
		<a class="cmp" href="/compare?a={inc.dir.entry_id}&b={inc.container.entry_id}"
			>Compare side by side →</a
		>
	{:else}
		<p class="note">
			Every file of this folder already exists somewhere else, but not gathered in a single folder.
		</p>
	{/if}
</article>

<style>
	.head {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
		margin-bottom: 10px;
	}
	.meta {
		color: var(--muted);
		font-size: 13px;
		margin-left: auto;
		white-space: nowrap;
	}
	.row {
		display: flex;
		align-items: center;
		gap: 8px;
		min-width: 0;
		margin-top: 4px;
	}
	.row :global(.path) {
		flex: 1;
		min-width: 0;
	}
	.tag {
		flex: none;
		width: 64px;
		font-size: 11px;
		font-weight: 700;
		text-transform: uppercase;
		color: var(--dup);
	}
	.tag.in {
		color: var(--ok);
	}
	.note {
		color: var(--muted);
		font-size: 12.5px;
		margin: 8px 0 0;
	}
	.cmp {
		display: inline-block;
		margin-top: 8px;
		font-size: 13px;
	}
</style>
