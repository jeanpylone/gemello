<script lang="ts">
	import { untrack } from 'svelte';
	import { page } from '$app/state';
	import { goto } from '$app/navigation';
	import {
		api,
		type Album,
		type Artist,
		type LibrarySummary,
		type Shot,
		type Shots,
		type Track
	} from '#lib/api.ts';
	import { bytes, count } from '#lib/format.ts';
	import { locale, t } from '#lib/i18n.svelte.ts';
	import EntryDetails from '#lib/components/EntryDetails.svelte';

	type Tab = 'photos' | 'music' | 'videos';
	const tab = $derived<Tab>(
		(['photos', 'music', 'videos'] as const).find((x) => x === page.url.searchParams.get('tab')) ??
			'photos'
	);
	const go = (t: Tab) => goto(`/library?tab=${t}`, { replaceState: true });

	let summary = $state<LibrarySummary | null>(null);
	api.library().then((s) => (summary = s));

	let sel = $state<number | null>(null);

	// Photos and videos: newest first, a page at a time.
	let shots = $state<Shots | null>(null);
	let loading = $state(false);
	async function loadShots(more = false) {
		if (tab === 'music' || loading) return;
		loading = true;
		try {
			const before = more ? shots?.items.at(-1)?.when : undefined;
			const next = await api.shots(tab === 'videos', before);
			shots = more && shots ? { ...next, items: [...shots.items, ...next.items] } : next;
		} finally {
			loading = false;
		}
	}
	$effect(() => {
		if (tab !== 'music') {
			untrack(() => {
				shots = null;
				sel = null;
				loadShots();
			});
		}
	});
	const monthKey = (secs: number) => new Date(secs * 1000).toISOString().slice(0, 7);
	const monthLabel = (m: string) => {
		const [y, mo] = m.split('-').map(Number);
		return new Date(Date.UTC(y, mo - 1, 1)).toLocaleDateString(locale(), {
			month: 'long',
			year: 'numeric',
			timeZone: 'UTC'
		});
	};
	const grouped = $derived.by(() => {
		const out: { month: string; items: Shot[] }[] = [];
		for (const s of shots?.items ?? []) {
			const m = monthKey(s.when);
			if (out.at(-1)?.month !== m) out.push({ month: m, items: [] });
			out.at(-1)!.items.push(s);
		}
		return out;
	});
	const monthCount = (m: string) => shots?.months.find((x) => x.month === m)?.count ?? 0;
	const clock = (secs: number | null | undefined) => {
		if (!secs) return '';
		const s = Math.round(secs);
		const h = Math.floor(s / 3600);
		const m = Math.floor((s % 3600) / 60);
		const r = String(s % 60).padStart(2, '0');
		return h ? `${h}:${String(m).padStart(2, '0')}:${r}` : `${m}:${r}`;
	};

	// Music: artists › albums › songs.
	let artists = $state<Artist[] | null>(null);
	let artist = $state<Artist | null>(null);
	let albums = $state<Album[] | null>(null);
	let album = $state<Album | null>(null);
	let tracks = $state<Track[] | null>(null);
	$effect(() => {
		if (tab === 'music' && artists === null) api.artists().then((a) => (artists = a));
	});
	async function pickArtist(a: Artist) {
		artist = a;
		album = null;
		tracks = null;
		albums = await api.albums(a.name);
		if (albums.length === 1) pickAlbum(albums[0]);
		else if (albums.length === 0) tracks = await api.tracks(a.name, null);
	}
	async function pickAlbum(al: Album) {
		album = al;
		tracks = await api.tracks(artist?.name ?? null, al.name);
	}
	const unknown = (s: string | null) => s ?? t('library.unknown');
</script>

<svelte:head><title>{t('nav.library')} · Gemello</title></svelte:head>

<div class="library">
	<div class="main">
		<header class="top">
			<h1>{t('nav.library')}</h1>
			<div class="seg" role="tablist" aria-label={t('nav.library')}>
				<button role="tab" aria-selected={tab === 'photos'} onclick={() => go('photos')}
					>{t('library.photos')}
					{#if summary}<span class="n">{count(summary.photos)}</span>{/if}</button
				>
				<button role="tab" aria-selected={tab === 'music'} onclick={() => go('music')}
					>{t('library.music')}
					{#if summary}<span class="n">{count(summary.tracks)}</span>{/if}</button
				>
				<button role="tab" aria-selected={tab === 'videos'} onclick={() => go('videos')}
					>{t('library.videos')}
					{#if summary}<span class="n">{count(summary.videos)}</span>{/if}</button
				>
			</div>
			<a
				class="search"
				href="/files?q={encodeURIComponent(
					tab === 'music' ? 'type:audio' : tab === 'videos' ? 'type:video' : 'type:image'
				)}">{t('library.as_list')}</a
			>
		</header>

		{#if tab !== 'music'}
			{#if shots && shots.items.length === 0}
				<div class="empty">
					<p><b>{t('library.empty_title')}</b></p>
					<p class="muted">{t('library.empty')}</p>
				</div>
			{/if}
			<nav class="months" aria-label={t('library.months')}>
				{#each shots?.months ?? [] as m (m.month)}
					<a href="#m-{m.month}">{monthLabel(m.month)} <span>{m.count}</span></a>
				{/each}
			</nav>
			{#each grouped as g (g.month)}
				<section class="month" id="m-{g.month}">
					<h2>{monthLabel(g.month)} <span class="muted">{count(monthCount(g.month))}</span></h2>
					<ul class="grid">
						{#each g.items as s (s.entry_id)}
							<li>
								<button
									class={['shot', { on: sel === s.entry_id }]}
									onclick={() => (sel = s.entry_id)}
									title="{s.name}{s.camera ? ` · ${s.camera}` : ''}"
								>
									<img src={api.thumbUrl(s.entry_id)} alt={s.name} loading="lazy" />
									{#if s.duration}<span class="dur">{clock(s.duration)}</span>{/if}
									{#if s.copies > 1}<span class="copies">×{s.copies}</span>{/if}
									{#if !s.taken}<span class="nodate" title={t('library.no_date')}>?</span>{/if}
								</button>
							</li>
						{/each}
					</ul>
				</section>
			{/each}
			{#if shots && shots.items.length < shots.total}
				<button class="more" disabled={loading} onclick={() => loadShots(true)}
					>{t('library.more', { n: count(shots.total - shots.items.length) })}</button
				>
			{/if}
		{:else}
			<div class="music">
				<ul class="col" aria-label={t('library.artists')}>
					{#each artists ?? [] as a (a.name)}
						<li>
							<button class={{ on: artist === a }} onclick={() => pickArtist(a)}>
								<span class="name">{unknown(a.name)}</span>
								<span class="muted">{t('library.n_tracks', { n: a.tracks })}</span>
							</button>
						</li>
					{:else}
						<li class="muted pad">{artists ? t('library.no_music') : t('common.loading')}</li>
					{/each}
				</ul>
				{#if artist}
					<ul class="col" aria-label={t('library.albums')}>
						{#each albums ?? [] as al (al.name)}
							<li>
								<button class={['album', { on: album === al }]} onclick={() => pickAlbum(al)}>
									<span class="cover" aria-hidden="true">
										♪<img
											src={api.thumbUrl(al.cover)}
											alt=""
											loading="lazy"
											onerror={(e) => e.currentTarget.remove()}
										/>
									</span>
									<span>
										<span class="name">{unknown(al.name)}</span>
										<span class="muted"
											>{al.year ?? ''}{al.year ? ' · ' : ''}{t('library.n_tracks', {
												n: al.tracks
											})} · {clock(al.seconds)}</span
										>
									</span>
								</button>
							</li>
						{/each}
					</ul>
				{/if}
				{#if tracks}
					<table class="tracks">
						<thead>
							<tr>
								<th>#</th>
								<th>{t('library.title')}</th>
								<th class="r">{t('library.length')}</th>
								<th class="r">{t('groups.size')}</th>
							</tr>
						</thead>
						<tbody>
							{#each tracks as tr (tr.entry_id)}
								<tr class={{ on: sel === tr.entry_id }} onclick={() => (sel = tr.entry_id)}>
									<td class="muted">{tr.track ?? ''}</td>
									<td>
										<button class="link" onclick={() => (sel = tr.entry_id)}
											>{tr.title ?? tr.name}</button
										>
									</td>
									<td class="r mono">{clock(tr.duration)}</td>
									<td class="r muted">{bytes(tr.size)}</td>
								</tr>
							{/each}
						</tbody>
					</table>
				{/if}
			</div>
		{/if}
		<p class="note muted">{t('library.note')}</p>
	</div>
	<aside class="pane" aria-label={t('files.details')}>
		{#if sel !== null}
			{#key sel}<EntryDetails id={sel} folder={undefined} />{/key}
		{:else}
			<p class="muted">{t('library.pick')}</p>
		{/if}
	</aside>
</div>

<style>
	.library {
		display: flex;
		flex-wrap: wrap;
		align-items: flex-start;
		min-height: calc(100vh - 60px);
	}
	.main {
		flex: 999 1 520px;
		min-width: 0;
		padding: 16px 20px 40px;
	}
	.top {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 12px 16px;
		margin-bottom: 12px;
	}
	h1 {
		margin: 0;
		font-size: 20px;
	}
	.seg {
		display: flex;
		border: 1px solid var(--border);
		border-radius: 8px;
		overflow: hidden;
	}
	.seg button {
		border: none;
		border-radius: 0;
		background: var(--surface);
		padding: 6px 12px;
		font-size: 13px;
		display: flex;
		gap: 6px;
		align-items: center;
	}
	.seg button + button {
		border-inline-start: 1px solid var(--border);
	}
	.seg button[aria-selected='true'] {
		background: var(--accent-soft);
		color: var(--accent);
		font-weight: 600;
	}
	.seg .n {
		font-size: 11px;
		color: var(--muted);
		font-weight: 400;
	}
	.search {
		margin-inline-start: auto;
		font-size: 13px;
	}
	.months {
		display: flex;
		flex-wrap: wrap;
		gap: 4px 6px;
		margin-bottom: 8px;
	}
	.months a {
		font-size: 12px;
		padding: 2px 8px;
		border-radius: 10px;
		background: var(--surface-2);
		color: inherit;
		text-decoration: none;
	}
	.months a span {
		color: var(--muted);
	}
	.month h2 {
		position: sticky;
		top: 0;
		z-index: 1;
		margin: 0;
		padding: 10px 0 6px;
		font-size: 14px;
		background: var(--bg);
		text-transform: capitalize;
	}
	.grid {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(140px, 1fr));
		gap: 4px;
	}
	.shot {
		position: relative;
		display: block;
		width: 100%;
		aspect-ratio: 1;
		padding: 0;
		border: 2px solid transparent;
		border-radius: 6px;
		overflow: hidden;
		background: var(--tile);
		cursor: pointer;
	}
	.shot.on {
		border-color: var(--accent);
	}
	.shot img {
		width: 100%;
		height: 100%;
		object-fit: cover;
		display: block;
	}
	.shot span {
		position: absolute;
		font-size: 11px;
		font-weight: 600;
		padding: 1px 6px;
		border-radius: 8px;
		color: #fff;
		background: rgb(0 0 0 / 55%);
	}
	.dur {
		inset-inline-end: 6px;
		bottom: 6px;
	}
	.copies {
		inset-inline-start: 6px;
		top: 6px;
		background: var(--dup) !important;
	}
	.nodate {
		inset-inline-end: 6px;
		top: 6px;
	}
	.more {
		margin: 16px auto;
		display: block;
	}
	.empty {
		padding: 24px;
		border: 1px dashed var(--border);
		border-radius: var(--radius);
		max-width: 60ch;
	}
	.music {
		display: flex;
		flex-wrap: wrap;
		gap: 12px;
		align-items: flex-start;
	}
	.col {
		list-style: none;
		margin: 0;
		padding: 4px;
		flex: 1 1 200px;
		max-width: 280px;
		max-height: 70vh;
		overflow: auto;
		border: 1px solid var(--border);
		border-radius: var(--radius);
		background: var(--surface);
	}
	.col button {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: 1px;
		width: 100%;
		padding: 6px 8px;
		border: none;
		border-radius: 6px;
		background: none;
		text-align: start;
		font-size: 13px;
		cursor: pointer;
	}
	.col button.album {
		flex-direction: row;
		align-items: center;
		gap: 8px;
	}
	.col button.album > span {
		display: flex;
		flex-direction: column;
		min-width: 0;
	}
	.cover {
		position: relative;
		display: grid;
		place-items: center;
		width: 40px;
		height: 40px;
		border-radius: 4px;
		background: var(--tile);
		color: var(--muted);
		flex: none;
		overflow: hidden;
	}
	.cover img {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
	.col button:hover {
		background: var(--surface-2);
	}
	.col button.on {
		background: var(--accent-soft);
	}
	.col .name {
		font-weight: 600;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		max-width: 100%;
	}
	.col .muted {
		font-size: 12px;
	}
	.pad {
		padding: 10px;
		font-size: 13px;
	}
	.tracks {
		flex: 2 1 320px;
		border-collapse: collapse;
		font-size: 13px;
		background: var(--surface);
		border: 1px solid var(--border);
		border-radius: var(--radius);
		overflow: hidden;
	}
	.tracks th,
	.tracks td {
		padding: 6px 10px;
		text-align: start;
		border-bottom: 1px solid var(--border);
	}
	.tracks th {
		font-size: 11px;
		color: var(--muted);
		font-weight: 600;
		text-transform: uppercase;
		letter-spacing: 0.04em;
	}
	.tracks .r {
		text-align: end;
	}
	.tracks tr {
		cursor: pointer;
	}
	.tracks tr.on td {
		background: var(--accent-soft);
	}
	.link {
		border: none;
		background: none;
		padding: 0;
		color: inherit;
		font: inherit;
		cursor: pointer;
		text-align: start;
	}
	.mono {
		font-family: var(--mono);
		font-size: 12px;
	}
	.note {
		margin-top: 24px;
		font-size: 12px;
		max-width: 75ch;
	}
	.pane {
		flex: 1 1 300px;
		max-width: 380px;
		min-width: 280px;
		align-self: stretch;
		padding: 16px;
		border-inline-start: 1px solid var(--border);
		background: var(--surface);
		position: sticky;
		top: 0;
	}
	@media (max-width: 900px) {
		.pane {
			max-width: none;
			position: static;
			border-inline-start: none;
			border-top: 1px solid var(--border);
		}
	}
</style>
