<script lang="ts">
	// Home: what needs attention, what Gemello noticed, and what to clean up.
	import { api, type Alert, type Recommendation, type Suggestion, type Watch } from '#lib/api.ts';
	import { cart, toast } from '#lib/cart.svelte.ts';
	import { ago, bytes } from '#lib/format.ts';
	import { t, type Key } from '#lib/i18n.svelte.ts';

	let watch = $state<Watch | null>(null);
	let recs = $state<Recommendation[] | null>(null);
	let busy = $state<string | null>(null);

	async function load() {
		const [w, r] = await Promise.allSettled([api.watch(), api.recommendations()]);
		if (w.status === 'fulfilled') watch = w.value;
		if (r.status === 'fulfilled') recs = r.value;
	}
	$effect(() => {
		load();
		const timer = setInterval(load, 60_000);
		return () => clearInterval(timer);
	});

	const SHOWN = 4;
	const RECS = 5;
	let allSuggestions = $state(false);
	let allRecs = $state(false);
	const shownRecs = $derived(allRecs ? (recs ?? []) : (recs ?? []).slice(0, RECS));
	const suggestions = $derived(
		allSuggestions ? (watch?.suggestions ?? []) : (watch?.suggestions ?? []).slice(0, SHOWN)
	);

	function alertText(a: Alert): string {
		const n =
			a.kind === 'sync_one_sided'
				? a.here + a.there
				: a.kind === 'backup_missing'
					? a.there
					: a.here;
		return t(`alert.${a.kind}` as Key, { n, path: a.path, peer: a.peer_path ?? '' });
	}

	async function declare(s: Suggestion) {
		busy = `s${s.entry_id}`;
		try {
			await api.setRole(s.entry_id, s.role, s.peer?.entry_id ?? null);
			toast(t('rules.saved'));
			await load();
		} catch (e) {
			toast((e as Error).message, true);
		}
		busy = null;
	}
	async function dismiss(s: Suggestion) {
		await api.dismissSuggestion(s.entry_id).catch(() => {});
		if (watch) watch.suggestions = watch.suggestions.filter((x) => x.entry_id !== s.entry_id);
	}

	async function add(r: Recommendation) {
		busy = r.id;
		try {
			const res = await api.addRecommendation(r.id);
			toast(t('rec.added', { n: res.added, size: bytes(res.bytes) }));
			await Promise.all([cart.refresh(), load()]);
		} catch (e) {
			toast((e as Error).message, true);
		}
		busy = null;
	}

	function recTitle(r: Recommendation): string {
		return t(`rec.${r.kind}` as Key, { n: r.groups, disks: r.volumes.join(' · ') });
	}
	const review: Record<Recommendation['kind'], string> = {
		twins: '/triage?which=folders',
		big_files: '/triage?which=files',
		copy_names: '/triage?which=files',
		transit: '/triage?which=files'
	};
</script>

{#if watch && watch.alerts.length > 0}
	<section>
		<h2>{t('alert.title')}</h2>
		<div class="list">
			{#each watch.alerts as a (`${a.kind}${a.entry_id}`)}
				<article class="card alert">
					<b>{alertText(a)}</b>
					<span class="muted num">
						{bytes(a.bytes)}
						{#if a.kind === 'sync_one_sided'}
							· {t('alert.sides', { here: a.here, there: a.there })}
						{:else if a.kind === 'single_copy' && a.there > 0}
							· {t('alert.this_machine_only', { n: a.there })}
						{:else if a.kind === 'backup_missing' && a.since}
							· {t('alert.last_backup', { when: ago(a.since) })}
						{/if}
					</span>
					{#if a.samples.length}
						<small class="muted">{t('alert.examples')} {a.samples.join(' · ')}</small>
					{/if}
				</article>
			{/each}
		</div>
	</section>
{/if}

<section>
	<h2>{t('rec.title')}</h2>
	{#if recs === null}
		<p class="muted">{t('home.computing')}</p>
	{:else if recs.length === 0}
		<p class="muted">{t('rec.none')}</p>
	{:else}
		<div class="list">
			{#each shownRecs as r (r.id)}
				<article class="card rec">
					<div class="gain num">{bytes(r.reclaimable)}</div>
					<div class="what">
						<b>{recTitle(r)}</b>
						<span class="muted">{t(`rec.${r.kind}_hint` as Key)}</span>
						{#if r.samples.length}
							<small class="muted samples">{r.samples.join(' · ')}</small>
						{/if}
					</div>
					<div class="acts">
						<a href={review[r.kind]}>{t('rec.review')}</a>
						<button class="primary" disabled={busy !== null} onclick={() => add(r)}
							>{t('rec.add', { size: bytes(r.reclaimable) })}</button
						>
					</div>
				</article>
			{/each}
		</div>
		{#if !allRecs && recs.length > RECS}
			<button class="more" onclick={() => (allRecs = true)}
				>{t('rec.more', { n: recs.length - RECS })}</button
			>
		{/if}
		<p class="muted small">{t('rec.safe')}</p>
	{/if}
</section>

{#if watch && watch.suggestions.length > 0}
	<section>
		<h2>{t('suggest.title')}</h2>
		<div class="list">
			{#each suggestions as s (s.entry_id)}
				<article class="card sugg">
					<div class="what">
						<b>
							{#if s.role === 'sync'}
								{t('suggest.sync', {
									path: s.path,
									tool: t(`suggest.tool.${s.because}` as Key)
								})}
							{:else if s.because === 'card_import'}
								{t('suggest.card_import', { path: s.path })}
							{:else}
								{t(`suggest.${s.role}` as Key, { path: s.path })}
							{/if}
						</b>
						<small class="muted">
							{t(`role.${s.role}_hint` as Key)}
							{#if s.peer}{t('suggest.twin', { peer: s.peer.path })}{/if}
						</small>
					</div>
					<div class="acts">
						<button onclick={() => dismiss(s)}>{t('suggest.dismiss')}</button>
						{#if (s.role === 'sync' || s.role === 'backup') && !s.peer}
							<a
								class="btn primary"
								href="/rules?entry={s.entry_id}&role={s.role}&path={encodeURIComponent(s.path)}"
								>{t('suggest.choose_peer')}</a
							>
						{:else}
							<button class="primary" disabled={busy !== null} onclick={() => declare(s)}
								>{t('suggest.declare', { role: t(`role.${s.role}` as Key) })}</button
							>
						{/if}
					</div>
				</article>
			{/each}
		</div>
		{#if !allSuggestions && watch.suggestions.length > SHOWN}
			<button class="more" onclick={() => (allSuggestions = true)}
				>{t('suggest.more', { n: watch.suggestions.length - SHOWN })}</button
			>
		{/if}
	</section>
{/if}

<style>
	section {
		margin-bottom: 28px;
	}
	h2 {
		font-size: 15px;
		margin: 0 0 10px;
	}
	.list {
		display: grid;
		grid-template-columns: minmax(0, 1fr);
		gap: 10px;
	}
	.muted {
		color: var(--muted);
	}
	.small {
		font-size: 12.5px;
		margin: 8px 0 0;
	}
	.alert {
		display: flex;
		flex-direction: column;
		gap: 4px;
		border-inline-start: 4px solid var(--dup);
		font-size: 13.5px;
	}
	.rec,
	.sugg {
		display: flex;
		align-items: center;
		gap: 16px;
	}
	.gain {
		flex: none;
		width: 6.5em;
		font-size: 22px;
		font-weight: 800;
		color: var(--dup);
	}
	.what {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 3px;
		font-size: 13.5px;
	}
	.what b {
		overflow-wrap: anywhere;
	}
	.samples {
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.acts {
		flex: none;
		display: flex;
		gap: 8px;
		align-items: center;
	}
	.acts a:not(.btn) {
		font-size: 13px;
	}
	.primary {
		background: var(--accent);
		border-color: var(--accent);
		color: #fff;
		font-weight: 600;
	}
	.btn {
		display: inline-block;
		padding: 5px 12px;
		border-radius: 8px;
		font-size: 13px;
		border: 1px solid var(--border);
	}
	.more {
		margin-top: 8px;
	}
	@media (max-width: 760px) {
		.rec,
		.sugg {
			flex-wrap: wrap;
		}
	}
</style>
