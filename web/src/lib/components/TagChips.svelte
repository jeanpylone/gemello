<script lang="ts">
	import type { TagOn } from '#lib/api.ts';
	import { t } from '#lib/i18n.svelte.ts';
	import { tags } from '#lib/tags.svelte.ts';

	/** The tags on an entry, as small coloured chips. */
	let { on, inherited = true }: { on: TagOn[]; inherited?: boolean } = $props();

	$effect(() => void tags.load());
	const shown = $derived(on.filter((o) => inherited || !o.inherited));
</script>

{#each shown as o (o.tag)}
	<span
		class={['chip', o.inherited && 'inh']}
		style:--c={tags.color(tags.byId(o.tag))}
		title={o.inherited ? t('tags.inherited') : undefined}
		>{tags.byId(o.tag)?.builtin === 'protected' ? '🛡 ' : ''}{tags.label(tags.byId(o.tag))}</span
	>
{/each}

<style>
	.chip {
		display: inline-flex;
		align-items: center;
		padding: 0 8px;
		border-radius: 999px;
		font-size: 11.5px;
		line-height: 18px;
		white-space: nowrap;
		color: var(--c);
		background: color-mix(in srgb, var(--c) 14%, transparent);
		border: 1px solid color-mix(in srgb, var(--c) 40%, transparent);
	}
	.chip.inh {
		border-style: dashed;
		background: none;
	}
</style>
