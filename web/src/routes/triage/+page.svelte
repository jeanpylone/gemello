<script lang="ts">
	import { untrack } from 'svelte';
	import { page } from '$app/state';
	import {
		api,
		type Copy,
		type SimilarView,
		type TriageItem,
		type TriageRequest
	} from '#lib/api.ts';
	import { cart, toast } from '#lib/cart.svelte.ts';
	import { bytes, count } from '#lib/format.ts';
	import { isRtl, locale, t, th, type Key } from '#lib/i18n.svelte.ts';
	import FilePreview from '#lib/components/FilePreview.svelte';
	import TagPicker from '#lib/components/TagPicker.svelte';
	import PurgeDialog from '#lib/components/PurgeDialog.svelte';
	import { tags } from '#lib/tags.svelte.ts';

	type Which = TriageRequest['which'];
	const SIZES = [1 << 20, 100 << 20, 1 << 30, 1];

	const asked = page.url.searchParams.get('which');
	let which = $state<Which>(
		asked === 'folders' ||
			asked === 'files' ||
			asked === 'photos' ||
			asked === 'deleted' ||
			asked === 'big'
			? asked
			: 'all'
	);
	let minSize = $state(1 << 20);
	/** Big files: what kind, and how long untouched (days; 0: any). */
	const KINDS = ['', 'video', 'archive', 'image', 'audio', 'other'] as const;
	const AGES = [0, 365, 3 * 365] as const;
	let fileKind = $state<(typeof KINDS)[number]>('');
	let olderDays = $state<number>(0);
	/** Big files start at 100 MiB. */
	const bigSizes = [100 << 20, 1 << 30, 4 * 2 ** 30];
	$effect(() => {
		if (which === 'big' && minSize < 100 << 20) minSize = 100 << 20;
	});
	let system = $state(false);

	let queue = $state<TriageItem[]>([]);
	let total = $state(0);
	let dismissedCount = $state(0);
	let loading = $state(false);
	let exhausted = $state(false);
	/** Put off for later, this session. */
	let skipped = $state<string[]>([]);
	/** What was decided, newest last (undo). */
	type Done =
		| { kind: 'added'; item: TriageItem; grp: number; bytes: number }
		| { kind: 'dismissed'; item: TriageItem }
		| { kind: 'kept'; item: TriageItem; entry: number; tag: number }
		| { kind: 'skipped'; item: TriageItem };
	let done = $state<Done[]>([]);
	/** The copy the user picked instead of the proposal. */
	let pick = $state<number | null>(null);
	// Pictures compared large, magnified at the same point.
	let zoom = $state(false);
	let focus = $state<{ x: number; y: number } | null>(null);
	function lens(e: PointerEvent) {
		const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
		focus = {
			x: Math.round(((e.clientX - r.left) / r.width) * 100),
			y: Math.round(((e.clientY - r.top) / r.height) * 100)
		};
	}
	let busy = $state(false);
	/** The contents of the file (all copies are the same), under them. */
	let showPreview = $state(localStorage.getItem('triage.preview') !== '0');
	$effect(() => localStorage.setItem('triage.preview', showPreview ? '1' : '0'));

	const item = $derived(queue[0] ?? null);
	const planned = $derived(done.reduce((n, d) => n + (d.kind === 'added' ? d.bytes : 0), 0));
	const decided = $derived(done.filter((d) => d.kind !== 'skipped').length);

	async function fetchMore(reset = false) {
		if (loading) return;
		loading = true;
		try {
			const q = await api.triage({
				which,
				min_size: minSize,
				file_kind: which === 'big' && fileKind ? fileKind : undefined,
				older_days: which === 'big' && olderDays ? olderDays : undefined,
				limit: 20,
				skip: [...skipped, ...(reset ? [] : queue.map((i) => i.id))],
				system
			});
			queue = reset ? q.items : [...queue, ...q.items];
			total = q.total;
			dismissedCount = q.dismissed;
			exhausted = q.items.length === 0;
		} catch (e) {
			toast((e as Error).message, true);
		}
		loading = false;
	}

	// Photos: fingerprints are computed on demand; follow a running analysis.
	let sim = $state<SimilarView | null>(null);
	let starting = $state(false);
	async function simRefresh() {
		const was = sim?.running;
		sim = await api.similarStatus().catch(() => null);
		if (was && !sim?.running) fetchMore(true);
	}
	$effect(() => {
		if (which !== 'photos') return;
		untrack(simRefresh);
		const timer = setInterval(simRefresh, 1500);
		return () => clearInterval(timer);
	});
	async function fingerprint() {
		starting = true;
		await api.scanSimilar().catch((e: Error) => toast(e.message, true));
		await simRefresh();
		starting = false;
	}

	// Filters changed: start again (only they are tracked).
	$effect(() => {
		void [which, minSize, system, fileKind, olderDays];
		untrack(() => {
			skipped = [];
			pick = null;
			exhausted = false;
			fetchMore(true);
		});
	});

	function next() {
		zoom = false;
		queue = queue.slice(1);
		pick = null;
		if (queue.length < 5 && !exhausted) fetchMore();
	}

	/** Every copy, in a stable order: kept, removed, left alone. */
	function copies(i: TriageItem): { c: Copy; role: 'keep' | 'remove' | 'other' }[] {
		const p = i.proposal;
		return [
			...(p.keep ? [{ c: p.keep, role: 'keep' as const }] : []),
			...(p.remove ?? []).map((c) => ({ c, role: 'remove' as const })),
			...(p.others ?? []).map((c) => ({ c, role: 'other' as const }))
		];
	}
	/** Roles once the user's pick is applied. */
	function roleOf(i: TriageItem, c: Copy, role: 'keep' | 'remove' | 'other') {
		if (pick === null || role === 'other') return role;
		return c.entry_id === pick ? 'keep' : 'remove';
	}

	async function accept() {
		if (!item || busy || item.addition.kind === 'included') return;
		busy = true;
		const it = item;
		const chosen = pick !== null && pick !== it.proposal.keep?.entry_id ? pick : null;
		const addition =
			chosen === null
				? it.addition
				: it.addition.kind === 'photos'
					? {
							kind: 'photos' as const,
							keep: chosen,
							remove: it.photos!.map((p) => p.entry_id).filter((id) => id !== chosen)
						}
					: { ...it.addition, keep: chosen };
		try {
			const r = await api.cartAdd(addition);
			if (r.added && r.grp !== undefined) {
				done.push({ kind: 'added', item: it, grp: r.grp, bytes: r.bytes });
				toast(t('cart.added', { size: bytes(r.bytes) }));
			} else {
				toast(t('cart.not_added', { reason: r.reason ?? '' }), true);
			}
			cart.refresh();
			next();
		} catch (e) {
			toast((e as Error).message, true);
		}
		busy = false;
	}
	/** Every copy of the file goes: asked twice (dialog, then a box to tick). */
	let purging = $state(false);
	async function purge() {
		const first = item && lead(item);
		if (!item || busy || !canPurge(item) || !first) return;
		busy = true;
		const it = item;
		try {
			const r = await api.cartAdd({ kind: 'purge', entry: first.entry_id });
			if (r.added && r.grp !== undefined) {
				done.push({ kind: 'added', item: it, grp: r.grp, bytes: r.bytes });
				toast(t('purge.added', { n: r.remove?.length ?? 0, size: bytes(r.bytes) }));
				if (r.others?.length) toast(t('purge.some_stay', { n: r.others.length }), true);
				next();
			} else {
				toast(
					r.reason === 'protected'
						? t('purge.protected')
						: t('cart.not_added', { reason: r.reason ?? '' }),
					true
				);
			}
			cart.refresh();
		} catch (e) {
			toast((e as Error).message, true);
		}
		busy = false;
	}
	/** Big files: kept on purpose (tag Keep on the content), not shown again. */
	async function keepIt() {
		const first = item && lead(item);
		if (!item || busy || !first) return;
		busy = true;
		const it = item;
		try {
			await tags.load();
			const tag = tags.list.find((x) => x.builtin === 'keep');
			if (!tag) throw new Error('keep');
			await api.tagApply(tag.id, [first.entry_id], true);
			done.push({ kind: 'kept', item: it, entry: first.entry_id, tag: tag.id });
			toast(t('big.kept'));
			next();
		} catch (e) {
			toast((e as Error).message, true);
		}
		busy = false;
	}
	function later() {
		if (!item) return;
		skipped.push(item.id);
		done.push({ kind: 'skipped', item });
		next();
	}
	async function notDuplicate() {
		if (!item || busy) return;
		busy = true;
		const it = item;
		try {
			await api.notDuplicate(it.id);
			done.push({ kind: 'dismissed', item: it });
			dismissedCount++;
			toast(t('triage.marked'));
			next();
		} catch (e) {
			toast((e as Error).message, true);
		}
		busy = false;
	}
	async function undo() {
		const d = done.pop();
		if (!d || busy) return;
		busy = true;
		try {
			if (d.kind === 'added') {
				await api.cartRemove(d.grp);
				cart.refresh();
			} else if (d.kind === 'kept') {
				await api.tagApply(d.tag, [d.entry], false);
			} else if (d.kind === 'dismissed') {
				await api.undoNotDuplicate(d.item.id);
				dismissedCount--;
			} else {
				skipped = skipped.filter((id) => id !== d.item.id);
			}
			queue = [d.item, ...queue];
			pick = null;
			toast(t('triage.undone'));
		} catch (e) {
			toast((e as Error).message, true);
		}
		busy = false;
	}
	async function restoreDismissed() {
		await api.undoNotDuplicate('*').catch((e: Error) => toast(e.message, true));
		fetchMore(true);
	}

	function onKey(e: KeyboardEvent) {
		const el = e.target as HTMLElement | null;
		if (e.ctrlKey || e.metaKey || e.altKey) return;
		if (el && ['INPUT', 'TEXTAREA', 'SELECT', 'VIDEO', 'AUDIO'].includes(el.tagName)) return;
		const k = e.key.toLowerCase();
		if (k === 'escape' && zoom) return (zoom = false);
		if (k === ' ' && (item?.kind === 'files' || item?.kind === 'deleted' || item?.kind === 'big'))
			return (e.preventDefault(), (showPreview = !showPreview));
		if (k === ' ' && item?.kind === 'photos') return (e.preventDefault(), (zoom = !zoom));
		if (k === 'z') return (e.preventDefault(), void undo());
		if (!item) return;
		if (k === 'enter') {
			e.preventDefault();
			if (item.kind === 'big') purging = true;
			else accept();
		} else if (k === 'k' && item.kind === 'big') keepIt();
		else if (k === 's') later();
		else if (k === 'i') notDuplicate();
		else if (k === 'delete' && canPurge(item)) (e.preventDefault(), (purging = true));
		else if (item.kind === 'deleted' || item.kind === 'big') return;
		else if (/^[1-9]$/.test(k)) {
			const all = copies(item);
			const n = Number(k) - 1;
			if (n < all.length && all[n].role !== 'other') pick = all[n].c.entry_id;
		} else if (k === 'arrowleft' || k === 'arrowright') {
			e.preventDefault();
			const all = copies(item).filter((x) => x.role !== 'other');
			const cur = all.findIndex((x) => x.c.entry_id === (pick ?? item!.proposal.keep?.entry_id));
			const step = (k === 'arrowright') !== isRtl() ? 1 : -1;
			pick = all[(cur + step + all.length) % all.length].c.entry_id;
		}
	}

	// Comparison: values that differ between copies stand out.
	const date = (ns: number) =>
		new Date(ns / 1e6).toLocaleString(locale(), { dateStyle: 'medium', timeStyle: 'short' });
	const differs = (i: TriageItem, f: (c: Copy) => string) =>
		new Set(copies(i).map((x) => f(x.c))).size > 1;
	/** The path, with what it shares with the other copies dimmed. */
	function parts(i: TriageItem, path: string): [string, string] {
		const all = copies(i).map((x) => x.c.path);
		let n = 0;
		while (all.every((p) => p[n] !== undefined && p[n] === path[n])) n++;
		const cut = path.lastIndexOf('/', n - 1) + 1;
		return [path.slice(0, cut), path.slice(cut)];
	}
	const name = (p: string) => p.slice(p.lastIndexOf('/') + 1) || p;
	/** The copy that names the item: the kept one, or the first to go. */
	const lead = (i: TriageItem) => i.proposal.keep ?? i.proposal.remove?.[0];
	/** Every copy can be deleted at once (asked twice). */
	const canPurge = (i: TriageItem) => i.kind === 'files' || i.kind === 'big';
	const day = (s: number) =>
		new Date(s * 1000).toLocaleDateString(locale(), { dateStyle: 'medium' });
	/** The copy to compare the kept folder with: the chosen one, or the first removed. */
	const compareWith = (i: TriageItem) =>
		(pick !== null && pick !== i.proposal.keep?.entry_id ? pick : null) ??
		i.proposal.remove?.[0]?.entry_id;
	const photo = (i: TriageItem, c: Copy) => i.photos?.find((p) => p.entry_id === c.entry_id);
	const px = (i: TriageItem, c: Copy) => {
		const p = photo(i, c);
		return p ? `${p.width} × ${p.height}` : '';
	};
	const sizeLabel = (s: number) =>
		s <= 1 ? t('triage.any_size') : t('triage.min', { size: bytes(s) });
</script>

<svelte:window onkeydown={onKey} />
<svelte:head><title>{t('triage.title')} · Gemello</title></svelte:head>

<h1>{t('triage.title')}</h1>
<p class="sub">{t('triage.intro')}</p>

<div class="filters">
	{#each ['all', 'folders', 'files', 'photos', 'big', 'deleted'] as const as w (w)}
		<button class={['chip', which === w && 'on']} onclick={() => (which = w)}
			>{t(`triage.${w}` as Key)}</button
		>
	{/each}
	{#if which !== 'photos' && which !== 'deleted'}
		<span class="sep"></span>
		{#each which === 'big' ? bigSizes : SIZES as s (s)}
			<button class={['chip', minSize === s && 'on']} onclick={() => (minSize = s)}
				>{sizeLabel(s)}</button
			>
		{/each}
	{/if}
	{#if which === 'big'}
		<span class="sep"></span>
		{#each KINDS as k (k)}
			<button class={['chip', fileKind === k && 'on']} onclick={() => (fileKind = k)}
				>{t(`big.kind.${k || 'all'}` as Key)}</button
			>
		{/each}
		<span class="sep"></span>
		{#each AGES as a (a)}
			<button class={['chip', olderDays === a && 'on']} onclick={() => (olderDays = a)}
				>{a === 0 ? t('big.any_age') : t('big.older', { n: a / 365 })}</button
			>
		{/each}
	{/if}
	<span class="sep"></span>
	<button class={['chip', system && 'on']} onclick={() => (system = !system)}
		>{t('triage.system')}</button
	>
	<span class="status">
		{t('triage.planned', { done: count(decided), size: bytes(planned) })}
		· {t('triage.left', { n: Math.max(0, total - decided) })}
	</span>
</div>
{#if which === 'photos' && sim}
	<div class="simbar">
		{#if sim.running}
			<span class="num"
				>{t('similar.running', { done: sim.running[0], total: sim.running[1] })}</span
			>
			<div class="meter">
				<i style:width="{sim.running[1] ? (sim.running[0] / sim.running[1]) * 100 : 0}%"></i>
			</div>
		{:else}
			<span class="num muted"
				>{@html th('similar.stats', { n: sim.fingerprinted })}{#if sim.undecodable}
					· {t('similar.undecodable', { n: sim.undecodable })}{/if}</span
			>
			<button disabled={starting} onclick={fingerprint}
				>{sim.fingerprinted ? t('similar.analyse_new') : t('similar.analyse')}</button
			>
		{/if}
	</div>
{/if}
<div class="prog" aria-hidden="true">
	<i style:width="{total ? Math.min(100, (decided / Math.max(total, 1)) * 100) : 0}%"></i>
</div>

{#if item}
	{@render group(item)}
{:else if loading}
	<p class="muted">{t('triage.loading')}</p>
{:else}
	<div class="card empty">
		<p><b>{t('triage.empty')}</b></p>
		<p class="muted">
			{#if which === 'photos'}{t('similar.intro')}{:else}{t('triage.empty_hint')}{/if}
		</p>
		{#if cart.count}<a class="button primary" href="/cart">{t('triage.open_cart')}</a>{/if}
	</div>
{/if}

{#if dismissedCount > 0}
	<p class="dismissed muted">
		{t('triage.dismissed', { n: dismissedCount })} ·
		<button class="link" onclick={restoreDismissed}>{t('triage.restore')}</button>
	</p>
{/if}

{#snippet photoRows(i: TriageItem, c: Copy)}
	<span class="row">
		<span>{t('triage.resolution')}</span>
		<span class={[differs(i, (x) => px(i, x)) && 'diff']}>{px(i, c)}</span>
	</span>
	<span class="row">
		<span>{t('triage.size')}</span>
		<span class={[differs(i, (x) => bytes(photo(i, x)?.size ?? 0)) && 'diff']}
			>{bytes(photo(i, c)?.size ?? 0)}</span
		>
	</span>
{/snippet}

{#snippet group(i: TriageItem)}
	<div class="head">
		<b class="title">{name(lead(i)?.path ?? '')}</b>
		<span class="facts">
			{#if i.kind === 'photos'}
				{t('triage.pictures', { n: copies(i).length })}
			{:else}
				{t('triage.copies', { n: copies(i).length })} ·
			{/if}
			{#if i.kind === 'folders'}
				{t('triage.files_in', { n: i.files })} ·
				{t(i.identical ? 'triage.identical' : 'triage.reorganised')} ·
			{/if}
			{#if i.kind !== 'photos'}{t('triage.each', { size: bytes(i.size) })}{/if}
			{#if i.deleted}· {t('deleted.when', { date: day(i.deleted) })}{/if}
		</span>
		{#if i.kind !== 'photos' && i.proposal.keep}
			{#key i.id}
				<span class="tagbox"><TagPicker entries={[i.proposal.keep.entry_id]} /></span>
			{/key}
		{/if}
		<span class="gain">{t('triage.gain', { size: bytes(i.proposal.bytes) })}</span>
	</div>
	{#if i.kind === 'photos'}<p class="muted note">{t('triage.photos_hint')}</p>{/if}
	{#if i.kind === 'deleted'}<p class="muted note">{t('deleted.hint')}</p>{/if}
	{#if i.kind === 'big'}<p class="muted note">{t('big.hint')}</p>{/if}
	<div class={['panes', i.kind === 'photos' && 'photos']}>
		{#each copies(i) as x, n (x.c.entry_id)}
			<button
				class={['pane', roleOf(i, x.c, x.role)]}
				disabled={x.role === 'other' || i.kind === 'deleted' || i.kind === 'big'}
				onclick={() => (pick = x.c.entry_id)}
			>
				<span class="top">
					<span class="k">{n + 1}</span>
					<span class={['tag', roleOf(i, x.c, x.role)]}
						>{t(
							roleOf(i, x.c, x.role) === 'keep'
								? 'triage.keep'
								: roleOf(i, x.c, x.role) === 'remove'
									? 'triage.remove'
									: 'triage.left_alone'
						)}</span
					>
				</span>
				{#if i.kind === 'photos'}
					<img src="/api/thumb/{x.c.entry_id}" alt={name(x.c.path)} loading="lazy" />
				{/if}
				<span class="path"
					><span class="same">{parts(i, x.c.path)[0]}</span><b>{parts(i, x.c.path)[1]}</b></span
				>
				{#if i.kind === 'photos'}
					{@render photoRows(i, x.c)}
				{/if}
				<span class="row">
					<span>{t('triage.modified')}</span>
					<span class={[differs(i, (c) => date(c.mtime)) && 'diff']}>{date(x.c.mtime)}</span>
				</span>
				<span class="row">
					<span>{t('triage.disk')}</span>
					<span class={[differs(i, (c) => c.volume ?? '') && 'diff']}>{x.c.volume}</span>
				</span>
			</button>
		{/each}
	</div>
	{#if i.kind === 'folders' && compareWith(i)}
		<a class="zoomlink" href="/compare?a={i.proposal.keep?.entry_id}&b={compareWith(i)}"
			>⇆ {t('triage.compare')}</a
		>
	{/if}
	{#if i.kind === 'photos'}
		<button class="link zoomlink" onclick={() => (zoom = true)}
			><span class="k">␣</span> {t('triage.zoom')}</button
		>
	{/if}
	{#if zoom && i.kind === 'photos'}
		<div class="zoom" role="dialog" aria-label={t('triage.zoom')}>
			<div class="zhead">
				<span>{t('triage.zoom_hint')}</span>
				<button onclick={() => (zoom = false)}>{t('triage.zoom_close')}</button>
			</div>
			<div class="zgrid" style:--n={copies(i).length}>
				{#each copies(i) as x, n (x.c.entry_id)}
					<figure class={roleOf(i, x.c, x.role)}>
						<div
							class="frame"
							role="presentation"
							onpointermove={lens}
							onpointerleave={() => (focus = null)}
						>
							<img
								src="/api/thumb/{x.c.entry_id}?size=large"
								alt={name(x.c.path)}
								style:transform={focus ? 'scale(3)' : 'none'}
								style:transform-origin={focus ? `${focus.x}% ${focus.y}%` : 'center'}
							/>
						</div>
						<figcaption>
							<button onclick={() => (pick = x.c.entry_id)} disabled={x.role === 'other'}
								><span class="k">{n + 1}</span>
								{t(
									roleOf(i, x.c, x.role) === 'keep'
										? 'triage.keep'
										: roleOf(i, x.c, x.role) === 'remove'
											? 'triage.remove'
											: 'triage.left_alone'
								)}</button
							>
							<span>{px(i, x.c)} · {bytes(photo(i, x.c)?.size ?? 0)}</span>
						</figcaption>
					</figure>
				{/each}
			</div>
		</div>
	{/if}
	{#if i.kind !== 'deleted' && i.kind !== 'big'}<div class="why">
			{#if pick !== null && pick !== i.proposal.keep?.entry_id}
				{t('reason.why', { why: t('reason.chosen') })}
			{:else if i.proposal.why}
				{t('reason.why', { why: t(`reason.${i.proposal.why}` as Key) })}
			{/if}
			· <a href="/rules">{t('triage.rules')}</a>
			<span class="muted">· {t('triage.pick_hint')}</span>
		</div>{/if}
	<div class="actions">
		{#if i.kind === 'big'}
			<button class="purge" disabled={busy} onclick={() => (purging = true)}
				><span class="k">↵</span> {t('purge.button')}…</button
			>
			<button class="primary" disabled={busy} onclick={keepIt}
				><span class="k">K</span> {t('big.keep')}</button
			>
			<button disabled={busy} onclick={later}><span class="k">S</span> {t('triage.later')}</button>
		{:else}
			<button class="primary" disabled={busy} onclick={accept}
				><span class="k">↵</span>
				{t(i.kind === 'deleted' ? 'deleted.again' : 'triage.accept')}</button
			>
			<button disabled={busy} onclick={later}><span class="k">S</span> {t('triage.later')}</button>
			<button disabled={busy} onclick={notDuplicate}
				><span class="k">I</span>
				{t(i.kind === 'deleted' ? 'deleted.keep' : 'triage.not_dup')}</button
			>
		{/if}
		<button disabled={busy || done.length === 0} onclick={undo}
			><span class="k">Z</span> {t('triage.undo')}</button
		>
		{#if i.kind === 'files'}
			<button class="purge" disabled={busy} onclick={() => (purging = true)}
				><span class="k">{t('purge.key')}</span> {t('purge.button')}</button
			>
		{/if}
		{#if i.kind !== 'deleted' && i.kind !== 'big'}
			<span class="muted hint"
				><span class="k">1</span><span class="k">2</span>… {t('triage.keep_this')}</span
			>
		{/if}
	</div>
	{#if purging && canPurge(i) && lead(i)}
		<PurgeDialog
			name={name(lead(i)!.path)}
			size={i.size}
			copies={copies(i).map((x) => x.c)}
			onconfirm={purge}
			onclose={() => (purging = false)}
		/>
	{/if}
	{#if (i.kind === 'files' || i.kind === 'deleted' || i.kind === 'big') && lead(i)}
		<button class="link zoomlink" onclick={() => (showPreview = !showPreview)}
			><span class="k">␣</span>
			{t(showPreview ? 'triage.preview_hide' : 'triage.preview')}</button
		>
		{#if showPreview}
			<div class="card filepeek">
				{#key lead(i)!.entry_id}
					<FilePreview id={lead(i)!.entry_id} name={name(lead(i)!.path)} />
				{/key}
			</div>
		{/if}
	{/if}
{/snippet}

<style>
	.sub,
	.muted {
		color: var(--muted);
	}
	.filters {
		display: flex;
		flex-wrap: wrap;
		gap: 6px;
		align-items: center;
		margin: 14px 0 8px;
	}
	.chip {
		border: 1px solid var(--border);
		border-radius: 99px;
		padding: 3px 11px;
		font-size: 12.5px;
		background: var(--card, transparent);
		cursor: pointer;
	}
	.chip.on {
		border-color: var(--accent);
		color: var(--accent);
		font-weight: 600;
	}
	.sep {
		width: 8px;
	}
	.status {
		margin-inline-start: auto;
		font-size: 13px;
		color: var(--muted);
	}
	.prog {
		height: 5px;
		border-radius: 9px;
		background: var(--border);
		overflow: hidden;
		margin-bottom: 18px;
	}
	.prog i {
		display: block;
		height: 100%;
		background: var(--accent);
	}
	.head {
		display: flex;
		flex-wrap: wrap;
		gap: 6px 14px;
		align-items: baseline;
		margin-bottom: 12px;
	}
	.title {
		font-size: 17px;
		overflow-wrap: anywhere;
	}
	.facts {
		color: var(--muted);
		font-size: 13px;
	}
	.gain {
		margin-inline-start: auto;
		font-weight: 700;
		color: var(--warn, #d9541e);
		white-space: nowrap;
	}
	.panes {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(min(100%, 320px), 1fr));
		gap: 12px;
	}
	.pane {
		display: flex;
		flex-direction: column;
		gap: 6px;
		text-align: start;
		font: inherit;
		color: inherit;
		background: var(--card, transparent);
		border: 2px solid var(--border);
		border-radius: 10px;
		padding: 11px 13px;
		cursor: pointer;
		min-width: 0;
	}
	.panes.photos {
		grid-template-columns: repeat(auto-fill, minmax(min(100%, 240px), 1fr));
	}
	.pane img {
		width: 100%;
		aspect-ratio: 4 / 3;
		object-fit: contain;
		background: var(--surface-2, rgba(127, 127, 127, 0.1));
		border-radius: 6px;
	}
	.simbar {
		display: flex;
		align-items: center;
		gap: 12px;
		margin: 0 0 8px;
		font-size: 13px;
	}
	.simbar .meter {
		flex: 1;
		max-width: 300px;
		height: 6px;
		border-radius: 3px;
		background: var(--border);
		overflow: hidden;
	}
	.simbar .meter i {
		display: block;
		height: 100%;
		background: var(--accent);
	}
	.zoomlink {
		display: inline-block;
		margin: 8px 12px 0 0;
	}
	.purge {
		color: #c92a2a;
		border-color: color-mix(in srgb, #e03131 45%, var(--border));
	}
	.tagbox {
		font-size: 13px;
		font-weight: normal;
	}
	.filepeek {
		height: 52vh;
		margin-top: 10px;
		padding: 10px;
	}
	.zoom {
		position: fixed;
		inset: 0;
		z-index: 50;
		background: rgba(10, 12, 16, 0.94);
		color: #eee;
		display: flex;
		flex-direction: column;
		padding: 14px;
		gap: 10px;
	}
	.zoom button {
		background: transparent;
		color: inherit;
		border: 1px solid rgba(255, 255, 255, 0.35);
	}
	.zoom button:disabled {
		opacity: 0.5;
	}
	.zoom .k {
		color: #222;
	}
	.zhead {
		display: flex;
		justify-content: space-between;
		align-items: center;
		font-size: 14px;
	}
	.zgrid {
		flex: 1;
		min-height: 0;
		display: grid;
		grid-template-columns: repeat(var(--n), minmax(0, 1fr));
		gap: 10px;
	}
	.zgrid figure {
		margin: 0;
		display: flex;
		flex-direction: column;
		gap: 6px;
		min-height: 0;
		border: 2px solid transparent;
		border-radius: 8px;
		padding: 4px;
	}
	.zgrid figure.keep {
		border-color: var(--ok, #2e9d6a);
	}
	.zgrid figure.remove {
		border-color: var(--danger, #d4572a);
	}
	.frame {
		flex: 1;
		min-height: 0;
		overflow: hidden;
		cursor: zoom-in;
		display: flex;
		align-items: center;
		justify-content: center;
	}
	.frame img {
		max-width: 100%;
		max-height: 100%;
		object-fit: contain;
		transition: transform 0.05s;
	}
	.zgrid figcaption {
		display: flex;
		justify-content: space-between;
		align-items: center;
		font-size: 13px;
	}
	.note {
		font-size: 13px;
		margin: 0 0 10px;
	}
	.pane.keep {
		border-color: var(--ok, #178a4c);
	}
	.pane.remove {
		border-color: var(--warn, #d9541e);
	}
	.pane:disabled {
		cursor: default;
		opacity: 0.75;
	}
	.top {
		display: flex;
		gap: 8px;
		align-items: center;
	}
	.tag {
		font-size: 11.5px;
		font-weight: 700;
		border-radius: 5px;
		padding: 1px 7px;
		background: var(--border);
	}
	.tag.keep {
		color: var(--ok, #178a4c);
		background: color-mix(in srgb, var(--ok, #178a4c) 14%, transparent);
	}
	.tag.remove {
		color: var(--warn, #d9541e);
		background: color-mix(in srgb, var(--warn, #d9541e) 14%, transparent);
	}
	.path {
		font: 12.5px var(--mono, ui-monospace, monospace);
		overflow-wrap: anywhere;
	}
	.same {
		color: var(--muted);
	}
	.row {
		display: flex;
		justify-content: space-between;
		gap: 8px;
		font-size: 13px;
		border-top: 1px dashed var(--border);
		padding-top: 4px;
	}
	.row span:first-child {
		color: var(--muted);
	}
	.diff {
		font-weight: 600;
		color: var(--accent);
	}
	.why {
		background: color-mix(in srgb, var(--accent) 10%, transparent);
		border-radius: 8px;
		padding: 8px 11px;
		font-size: 13px;
		margin-top: 12px;
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
		align-items: center;
		margin-top: 14px;
	}
	.primary {
		background: var(--accent);
		border-color: var(--accent);
		color: #fff;
		font-weight: 600;
	}
	.k {
		font:
			600 11px ui-monospace,
			monospace;
		border: 1px solid var(--border);
		border-bottom-width: 2px;
		border-radius: 4px;
		padding: 0 5px;
		color: var(--muted);
		background: var(--card, transparent);
	}
	.primary .k {
		color: #fff;
		border-color: rgba(255, 255, 255, 0.5);
		background: transparent;
	}
	.hint {
		font-size: 12.5px;
		display: inline-flex;
		gap: 3px;
		align-items: center;
	}
	.empty {
		padding: 22px;
	}
	.dismissed {
		margin-top: 22px;
		font-size: 13px;
	}
	.link {
		background: none;
		border: 0;
		color: var(--accent);
		cursor: pointer;
		font-size: 13px;
		padding: 0;
	}
</style>
