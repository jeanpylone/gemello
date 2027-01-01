<script lang="ts">
	import { untrack } from 'svelte';
	import { page } from '$app/state';
	import { goto } from '$app/navigation';
	import {
		api,
		type Album,
		type Artist,
		type FileFilter,
		type Music,
		type ShotFilter,
		type LibrarySummary,
		type Shots,
		type Track
	} from '#lib/api.ts';
	import { bytes, count } from '#lib/format.ts';
	import { locale, t } from '#lib/i18n.svelte.ts';
	import BurstDialog from '#lib/components/BurstDialog.svelte';
	import EntryDetails from '#lib/components/EntryDetails.svelte';
	import LibraryFilters from '#lib/components/LibraryFilters.svelte';
	import LibraryMap from '#lib/components/LibraryMap.svelte';
	import SongVersions from '#lib/components/SongVersions.svelte';

	type Tab = 'photos' | 'music' | 'videos';
	const tab = $derived<Tab>(
		(['photos', 'music', 'videos'] as const).find((x) => x === page.url.searchParams.get('tab')) ??
			'photos'
	);
	const go = (t: Tab) => goto(`/library?tab=${t}`, { replaceState: true });

	// What is shown is in the address: it can be linked to.
	const param = (k: string) => page.url.searchParams.get(k);
	const map = $derived(tab !== 'music' && param('view') === 'map');
	const versions = $derived(tab === 'music' && param('view') === 'versions');
	const num = (k: string) => {
		const v = param(k);
		return v && Number.isFinite(Number(v)) ? Number(v) : undefined;
	};
	const yesNo = (k: string) => (param(k) === null ? undefined : param(k) === '1');
	const files = $derived<FileFilter>({
		min_size: num('min_size'),
		max_size: num('max_size'),
		min_seconds: num('min_seconds'),
		max_seconds: num('max_seconds'),
		format: param('format') ?? undefined,
		disk: num('disk'),
		dup: yesNo('dup')
	});
	const filter = $derived<ShotFilter>({
		...files,
		min_pixels: num('min_pixels'),
		max_pixels: num('max_pixels'),
		min_side: num('min_side'),
		max_side: num('max_side'),
		dated: yesNo('dated'),
		video: tab === 'videos',
		year: Number(param('year')) || undefined,
		camera: param('camera') ?? undefined,
		small: param('small') === '1' || undefined,
		system: param('system') === '1' || undefined
	});
	function set(changes: Record<string, string | null>) {
		const q = new URLSearchParams(page.url.search);
		for (const [k, v] of Object.entries(changes)) {
			if (v === null) q.delete(k);
			else q.set(k, v);
		}
		goto(`/library?${q}`, { replaceState: true, reset: false });
	}

	let summary = $state<LibrarySummary | null>(null);
	api.library().then((s) => (summary = s));

	let sel = $state<number | null>(null);

	// Photos and videos: newest first, a page at a time.
	let shots = $state<Shots | null>(null);
	let loading = $state(false);
	/** The last lists of choices: they stay while the next page comes. */
	let choices = $state<Pick<Shots, 'formats' | 'disks'>>({ formats: [], disks: [] });
	/** The part of the world the map shows. */
	let area = $state<string | undefined>();
	/** Started from this month (`2023-06`), not from the newest. */
	let from = $state<string | null>(null);
	let asked = 0;
	async function loadShots(more = false) {
		if (tab === 'music' || (more && loading)) return;
		const mine = ++asked;
		loading = true;
		try {
			const [y, m] = (from ?? '').split('-').map(Number);
			const start: [number, number] | undefined = from ? [Date.UTC(y, m, 1) / 1000, 0] : undefined;
			const next = await api.shots({ ...filter, area }, more ? shots?.next : start);
			if (mine !== asked) return;
			choices = next;
			shots = more && shots ? { ...next, items: [...shots.items, ...next.items] } : next;
		} finally {
			if (mine === asked) loading = false;
		}
	}
	function startAt(month: string | null) {
		from = month;
		loadShots();
	}
	let was = '';
	$effect(() => {
		const now = JSON.stringify([filter, map]);
		if (tab === 'music' || now === was) return;
		untrack(() => {
			was = now;
			shots = null;
			sel = null;
			from = null;
			area = undefined;
			// The map says what it shows first.
			loadShots();
		});
	});
	const cameraLabel = (c: string) => c || t('library.unknown');
	let burst = $state<number | null>(null);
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
		const out: { month: string; items: Shots['items'] }[] = [];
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
	let music = $state<Music | null>(null);
	let heard = '';
	$effect(() => {
		const now = JSON.stringify(files);
		if (tab !== 'music' || (artists !== null && now === heard)) return;
		untrack(async () => {
			heard = now;
			artist = null;
			album = null;
			albums = null;
			tracks = null;
			const [a, m] = await Promise.all([api.artists(files), api.music(files)]);
			if (now !== heard) return;
			artists = a;
			music = m;
		});
	});
	const filtered = $derived(
		Object.values({ ...filter, video: undefined, small: undefined, system: undefined }).some(
			(v) => v !== undefined
		)
	);
	async function pickArtist(a: Artist) {
		artist = a;
		album = null;
		tracks = null;
		albums = await api.albums(a.name, files);
		if (albums.length === 1) pickAlbum(albums[0]);
		else if (albums.length === 0) tracks = await api.tracks(a.name, null, files);
	}
	async function pickAlbum(al: Album) {
		album = al;
		tracks = await api.tracks(artist?.name ?? null, al.name, files);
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
			<div class="filters">
				<div class="seg" role="group" aria-label={t('library.view')}>
					<button aria-pressed={!map} onclick={() => set({ view: null })}
						>{t('library.grid')}</button
					>
					<button aria-pressed={map} onclick={() => set({ view: 'map' })}>{t('library.map')}</button
					>
				</div>
				<label
					>{t('library.year')}
					<select
						value={filter.year ?? ''}
						onchange={(e) => set({ year: e.currentTarget.value || null })}
					>
						<option value="">{t('library.all_years')}</option>
						{#each shots?.years ?? [] as y (y.year)}
							<option value={y.year}>{y.year} ({count(y.count)})</option>
						{/each}
					</select></label
				>
				<label
					>{t('library.camera')}
					<select
						value={filter.camera === undefined ? '*' : filter.camera}
						onchange={(e) =>
							set({ camera: e.currentTarget.value === '*' ? null : e.currentTarget.value })}
					>
						<option value="*">{t('library.all_cameras')}</option>
						{#each shots?.cameras ?? [] as c (c.camera)}
							<option value={c.camera}>{cameraLabel(c.camera)} ({count(c.count)})</option>
						{/each}
					</select></label
				>
				{#if filter.system || shots?.system}
					<label class="check"
						><input
							type="checkbox"
							checked={filter.system ?? false}
							onchange={(e) => set({ system: e.currentTarget.checked ? '1' : null })}
						/>
						{filter.system
							? t('library.system_shown')
							: t('library.system', { n: shots?.system ?? 0 })}</label
					>
				{/if}
				{#if !map && (filter.small || shots?.small)}
					<label class="check"
						><input
							type="checkbox"
							checked={filter.small ?? false}
							onchange={(e) => set({ small: e.currentTarget.checked ? '1' : null })}
						/>
						{t('library.small', { n: shots?.small ?? 0 })}</label
					>
				{/if}
			</div>
			<LibraryFilters
				{tab}
				{filter}
				formats={choices.formats}
				disks={choices.disks}
				total={shots?.total}
				{set}
			/>
			{#if !map && shots && shots.items.length === 0}
				<div class="empty">
					{#if filtered}
						<p><b>{t('library.no_match')}</b></p>
					{:else}
						<p><b>{t('library.empty_title')}</b></p>
						<p class="muted">{t('library.empty')}</p>
					{/if}
				</div>
			{/if}
			{#if map}
				<LibraryMap
					filter={{ ...filter, small: undefined }}
					onarea={(a) => {
						if (a === area) return;
						area = a;
						loadShots();
					}}
				/>
				<p class="muted small">
					{t('library.map_note', { n: area && shots ? shots.total : 0 })}
				</p>
			{/if}
			{#if filter.year}
				<nav class="months" aria-label={t('library.months')}>
					{#each shots?.months ?? [] as m (m.month)}
						<button
							aria-pressed={from === m.month}
							onclick={() => startAt(from === m.month ? null : m.month)}
							>{monthLabel(m.month)} <span>{count(m.count)}</span></button
						>
					{/each}
				</nav>
			{:else if !map}
				<nav class="months" aria-label={t('library.year')}>
					{#each shots?.years ?? [] as y (y.year)}
						<button onclick={() => set({ year: String(y.year) })}
							>{y.year} <span>{count(y.count)}</span></button
						>
					{/each}
				</nav>
			{/if}
			{#each grouped as g (g.month)}
				<section class="month" id="m-{g.month}">
					<h2>{monthLabel(g.month)} <span class="muted">{count(monthCount(g.month))}</span></h2>
					<ul class="grid">
						{#each g.items as s (s.entry_id)}
							<li>
								<button
									class={['shot', { on: sel === s.entry_id }]}
									onclick={() => {
										sel = s.entry_id;
										if (s.burst) burst = s.entry_id;
									}}
									title="{s.name}{s.camera ? ` · ${s.camera}` : ''}"
								>
									<img src={api.thumbUrl(s.entry_id)} alt={s.name} loading="lazy" />
									{#if s.duration}<span class="dur">{clock(s.duration)}</span>{/if}
									{#if s.burst}<span class="dur" title={t('library.burst', { n: s.burst })}
											>▣ {s.burst}</span
										>{/if}
									{#if s.copies > 1}<span class="copies">×{s.copies}</span>{/if}
									{#if !s.taken}<span class="nodate" title={t('library.no_date')}>?</span>{/if}
								</button>
							</li>
						{/each}
					</ul>
				</section>
			{/each}
			{#if shots?.next}
				<button class="more" disabled={loading} onclick={() => loadShots(true)}
					>{t('library.show_more')}</button
				>
			{/if}
		{:else}
			<div class="filters">
				<div class="seg" role="group" aria-label={t('library.view')}>
					<button aria-pressed={!versions} onclick={() => set({ view: null })}
						>{t('library.artists')}</button
					>
					<button aria-pressed={versions} onclick={() => set({ view: 'versions' })}
						>{t('library.versions')}</button
					>
				</div>
			</div>
			{#if !versions}
				<LibraryFilters
					{tab}
					{filter}
					formats={music?.formats ?? []}
					disks={music?.disks ?? []}
					total={music?.total}
					{set}
				/>
			{/if}
			{#if versions}<SongVersions />{:else}<div class="music">
					<ul class="col" aria-label={t('library.artists')}>
						{#each artists ?? [] as a (a.name)}
							<li>
								<button class={{ on: artist === a }} onclick={() => pickArtist(a)}>
									<span class="name">{unknown(a.name)}</span>
									<span class="muted">{t('library.n_tracks', { n: a.tracks })}</span>
								</button>
							</li>
						{:else}
							<li class="muted pad">
								{artists
									? t(filtered ? 'library.no_match' : 'library.no_music')
									: t('common.loading')}
							</li>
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
				</div>{/if}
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
{#if burst !== null}<BurstDialog id={burst} onclose={() => (burst = null)} />{/if}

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
	.seg button[aria-selected='true'],
	.seg button[aria-pressed='true'] {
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
	.muted {
		color: var(--muted);
	}
	.filters {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px 14px;
		margin-bottom: 12px;
		font-size: 13px;
	}
	.filters label {
		display: flex;
		align-items: center;
		gap: 6px;
		color: var(--muted);
	}
	.filters select {
		max-width: 240px;
	}
	.small {
		font-size: 12px;
	}
	.months button {
		border: none;
		cursor: pointer;
		font-size: 12px;
		padding: 2px 8px;
		border-radius: 10px;
		background: var(--surface-2);
		color: inherit;
		text-decoration: none;
	}
	.months button[aria-pressed='true'] {
		background: var(--accent);
		color: #fff;
	}
	.months button[aria-pressed='true'] span {
		color: inherit;
	}
	.months button span {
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
