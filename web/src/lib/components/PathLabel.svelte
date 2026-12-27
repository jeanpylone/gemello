<script lang="ts">
	import { splitPath } from '#lib/format.ts';
	import Reveal from './Reveal.svelte';

	let {
		path,
		online = true,
		reveal = true
	}: {
		path: string;
		online?: boolean;
		/** A button shows it in the file manager (or copies the path). */
		reveal?: boolean;
	} = $props();
	const parts = $derived(splitPath(path));
</script>

<!-- The parent part shrinks first so the folder/file name stays readable. -->
<span class={['path', 'mono', { offline: !online }]} title={path} dir="ltr"
	><span class="dir">{parts[0]}</span><span class="leaf">{parts[1]}</span>{#if reveal}<span
			class="act"><Reveal {path} /></span
		>{/if}</span
>

<style>
	.path {
		display: flex;
		min-width: 0;
		white-space: nowrap;
	}
	.dir {
		color: var(--muted);
		overflow: hidden;
		text-overflow: ellipsis;
		flex: 0 1 auto;
		min-width: 2ch;
	}
	.leaf {
		font-weight: 600;
		overflow: hidden;
		text-overflow: ellipsis;
		/* The name stays readable; the parent path shrinks first. */
		flex: 0 0 auto;
		max-width: 80%;
	}
	.act {
		flex: 0 0 auto;
		display: inline-flex;
	}
	/* Out of the way until the path is pointed at (always there on touch). */
	@media (hover: hover) {
		.act {
			opacity: 0;
		}
		.path:hover .act,
		.path:focus-within .act {
			opacity: 1;
		}
	}
	.offline {
		opacity: 0.6;
	}
</style>
