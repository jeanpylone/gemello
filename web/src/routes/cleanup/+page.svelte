<script lang="ts">
	import { api } from '#lib/api.ts';
	import { bytes, count, percent } from '#lib/format.ts';
	import { t, type Key } from '#lib/i18n.svelte.ts';

	/** What Gemello found worth a look, each with where to deal with it. */
	type Card = {
		id: string;
		tone: 'dup' | 'unique' | 'bad' | 'plain';
		title: Key;
		text: Key;
		action: Key;
		href: string;
		/** The figure, once known; null: nothing to do. */
		value: string | null | undefined;
	};
	const UNBACKED = 'type:image,video backup:no';
	let cards = $state<Card[]>([
		{
			id: 'dup',
			tone: 'dup',
			title: 'cleanup.dup',
			text: 'cleanup.dup_text',
			action: 'cleanup.dup_go',
			href: '/cleanup/files',
			value: undefined
		},
		{
			id: 'unique',
			tone: 'unique',
			title: 'cleanup.unique',
			text: 'cleanup.unique_text',
			action: 'cleanup.unique_go',
			href: `/files?${new URLSearchParams({ q: UNBACKED })}`,
			value: undefined
		},
		{
			id: 'damaged',
			tone: 'bad',
			title: 'cleanup.damaged',
			text: 'cleanup.damaged_text',
			action: 'cleanup.damaged_go',
			href: '/integrity',
			value: undefined
		},
		{
			id: 'folders',
			tone: 'plain',
			title: 'cleanup.folders',
			text: 'cleanup.folders_text',
			action: 'cleanup.folders_go',
			href: '/cleanup/folders',
			value: undefined
		},
		{
			id: 'near',
			tone: 'plain',
			title: 'cleanup.near',
			text: 'cleanup.near_text',
			action: 'cleanup.near_go',
			href: '/cleanup/near',
			value: undefined
		},
		{
			id: 'big',
			tone: 'plain',
			title: 'cleanup.big',
			text: 'cleanup.big_text',
			action: 'cleanup.big_go',
			href: '/cleanup/big',
			value: undefined
		},
		{
			id: 'photos',
			tone: 'plain',
			title: 'cleanup.photos',
			text: 'cleanup.photos_text',
			action: 'cleanup.photos_go',
			href: '/cleanup/photos',
			value: undefined
		},
		{
			id: 'versions',
			tone: 'plain',
			title: 'cleanup.versions',
			text: 'cleanup.versions_text',
			action: 'cleanup.versions_go',
			href: '/cleanup/versions',
			value: undefined
		},
		{
			id: 'empty',
			tone: 'plain',
			title: 'cleanup.empty',
			text: 'cleanup.empty_text',
			action: 'cleanup.empty_go',
			href: '/cleanup/empty',
			value: undefined
		},
		{
			id: 'back',
			tone: 'plain',
			title: 'cleanup.back',
			text: 'cleanup.back_text',
			action: 'cleanup.back_go',
			href: '/cleanup/deleted',
			value: undefined
		}
	]);
	const set = (id: string, value: string | null) => {
		const c = cards.find((x) => x.id === id);
		if (c) c.value = value;
	};
	const failed = (id: string) => () => set(id, null);

	api
		.overview()
		.then((o) =>
			set(
				'dup',
				o.reclaim.reclaimable
					? t('cleanup.dup_value', { size: bytes(o.reclaim.reclaimable) })
					: null
			)
		)
		.catch(failed('dup'));
	api
		.findCount(UNBACKED)
		.then((c) =>
			set(
				'unique',
				c.items ? t('cleanup.unique_value', { n: c.items, size: bytes(c.bytes) }) : null
			)
		)
		.catch(failed('unique'));
	api
		.background()
		.then((b) =>
			set(
				'damaged',
				b.damaged
					? t('cleanup.damaged_value', { n: b.damaged })
					: b.hashed < b.files
						? t('cleanup.damaged_progress', { pc: percent(b.hashed, b.files) })
						: null
			)
		)
		.catch(failed('damaged'));
	api
		.twins({ limit: 1 })
		.then((p) => set('folders', p.total ? t('cleanup.folders_value', { n: p.total }) : null))
		.catch(failed('folders'));
	api
		.near({ limit: 1 })
		.then((p) => set('near', p.total ? t('cleanup.near_value', { n: p.total }) : null))
		.catch(failed('near'));
	api
		.big({ min_size: 1 << 30, limit: 1 })
		.then((b) =>
			set(
				'big',
				b.total ? t('cleanup.big_value', { n: b.total, size: bytes(b.total_bytes) }) : null
			)
		)
		.catch(failed('big'));
	api
		.similarStatus()
		.then((s) =>
			set(
				'photos',
				s.fingerprinted
					? t('cleanup.photos_value', { n: count(s.fingerprinted) })
					: t('cleanup.photos_none')
			)
		)
		.catch(failed('photos'));
	api
		.alike('video', 0, 1)
		.then((a) => {
			const n = a.counts.reduce((x, y) => x + y, 0);
			set('versions', n ? t('cleanup.versions_value', { n }) : null);
			// Straight to the first kind that has some.
			const c = cards.find((x) => x.id === 'versions');
			const first = (['video', 'audio', 'document'] as const).find((_, i) => a.counts[i]);
			if (c && first) c.href = `/cleanup/versions?show=${first}`;
		})
		.catch(failed('versions'));
	api
		.emptyDirs()
		.then((e) => set('empty', e.total ? t('cleanup.empty_value', { n: e.total }) : null))
		.catch(failed('empty'));
	api
		.deleted()
		.then((d) =>
			set(
				'back',
				d.back.length
					? t('cleanup.back_value', { n: d.back.length, size: bytes(d.back_bytes) })
					: null
			)
		)
		.catch(failed('back'));
</script>

<p class="sub">{t('cleanup.intro')}</p>

<div class="cards">
	{#each cards as c (c.id)}
		<a class={['card', c.tone, { quiet: c.value === null }]} href={c.href}>
			<span class="kicker">{t(c.title)}</span>
			<span class="value">
				{#if c.value === undefined}<span class="muted">…</span>{:else if c.value === null}<span
						class="muted">{t('cleanup.nothing')}</span
					>{:else}{c.value}{/if}
			</span>
			<span class="text">{t(c.text)}</span>
			<span class="go">{t(c.action)} →</span>
		</a>
	{/each}
</div>

<style>
	.sub {
		margin: 4px 0 20px;
		color: var(--muted);
	}
	.cards {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(260px, 1fr));
		gap: 12px;
	}
	.card {
		display: flex;
		flex-direction: column;
		gap: 6px;
		padding: 16px;
		border: 1px solid var(--border);
		border-radius: var(--radius);
		background: var(--surface);
		color: inherit;
		text-decoration: none;
	}
	.card:hover {
		border-color: var(--accent);
	}
	.card:focus-visible {
		outline: 2px solid var(--accent);
		outline-offset: 2px;
	}
	.kicker {
		font-size: 12px;
		font-weight: 600;
		color: var(--muted);
	}
	.dup .kicker {
		color: var(--dup-strong);
	}
	.unique .kicker {
		color: var(--unique);
	}
	.bad:not(.quiet) .kicker,
	.bad:not(.quiet) .value {
		color: var(--bad);
	}
	.value {
		font-size: 20px;
		font-weight: 700;
		font-variant-numeric: tabular-nums;
	}
	.quiet .value {
		font-size: 15px;
		font-weight: 500;
	}
	.text {
		color: var(--muted);
		line-height: 1.45;
		font-size: 13px;
	}
	.go {
		margin-top: auto;
		padding-top: 6px;
		font-size: 13px;
		font-weight: 600;
		color: var(--accent);
	}
</style>
