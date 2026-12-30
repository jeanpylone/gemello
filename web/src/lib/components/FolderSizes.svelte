<script lang="ts">
	import { page } from '$app/state';
	import { goto } from '$app/navigation';
	import { setContext } from 'svelte';
	import { SvelteMap } from 'svelte/reactivity';
	import {
		api,
		type DirOrder,
		type RoleName,
		type Summary,
		type TagOn,
		type Volume
	} from '#lib/api.ts';
	import { t } from '#lib/i18n.svelte.ts';
	import IndexTree from '#lib/components/IndexTree.svelte';

	let summary = $state<Summary | null>(null);
	// Folder roles, shown on their rows.
	const roles = new SvelteMap<number, RoleName>();
	setContext('roles', { get: (id: number) => roles.get(id) });
	// Folders' own tags, shown on their rows.
	const folderTags = new SvelteMap<number, TagOn[]>();
	setContext('folderTags', {
		get: (id: number) => folderTags.get(id),
		set: (id: number, on: TagOn[]) => folderTags.set(id, on)
	});
	api.tagFolders().then((pairs) => {
		for (const [dir, tag] of pairs) folderTags.set(dir, [...(folderTags.get(dir) ?? []), { tag }]);
	});
	$effect(() => {
		api.roles().then((rs) => rs.forEach((r) => roles.set(r.entry_id, r.role)));
	});
	let error = $state<string | null>(null);
	$effect(() => {
		api
			.summary()
			.then((s) => (summary = s))
			.catch((e: Error) => (error = e.message));
	});

	const ORDERS: DirOrder[] = ['size', 'duplicated', 'name'];
	const order = $derived<DirOrder>(
		(ORDERS as string[]).includes(page.url.searchParams.get('order') ?? '')
			? (page.url.searchParams.get('order') as DirOrder)
			: 'size'
	);
	function setOrder(o: DirOrder) {
		const u = new URL(page.url.href);
		u.searchParams.set('order', o);
		goto(u, { replaceState: true });
	}

	type Machine = { name: string; remote: boolean; volumes: Volume[] };
	const sum = (vs: Volume[], f: (v: Volume) => number) => vs.reduce((a, v) => a + f(v), 0);
	const byName = (a: string, b: string) => a.localeCompare(b, undefined, { numeric: true });
	const label = (v: Volume) => v.label ?? v.mount_hint ?? v.fs_uuid;

	const machines = $derived.by((): Machine[] => {
		const m = new Map<string, Machine>();
		for (const v of summary?.volumes ?? []) {
			const key = v.remote ? v.node : '';
			if (!m.has(key)) m.set(key, { name: v.node, remote: v.remote, volumes: [] });
			m.get(key)!.volumes.push(v);
		}
		const sortVolumes = (vs: Volume[]) =>
			vs.sort((a, b) =>
				order === 'name'
					? byName(label(a), label(b))
					: order === 'duplicated'
						? b.dup_bytes - a.dup_bytes || b.bytes - a.bytes
						: b.bytes - a.bytes
			);
		// This machine first, then the others.
		return [...m.values()]
			.map((x) => ({ ...x, volumes: sortVolumes(x.volumes) }))
			.sort((a, b) => Number(a.remote) - Number(b.remote) || byName(a.name, b.name));
	});
	const total = $derived(sum(summary?.volumes ?? [], (v) => v.bytes));
</script>

<div class="sizes">
	<div class="top">
		<p class="sub">{t('tree.intro')}</p>
		<div class="seg" role="group" aria-label={t('tree.order')}>
			{#each ORDERS as o (o)}
				<button type="button" class={{ on: order === o }} onclick={() => setOrder(o)}
					>{t(`tree.order.${o}`)}</button
				>
			{/each}
		</div>
	</div>

	{#if error}
		<p class="error">{error}</p>
	{:else if !summary}
		<p class="sub">{t('common.loading')}</p>
	{:else if summary.volumes.length === 0}
		<div class="card empty">
			<p>{t('tree.nothing')}</p>
			<a href="/folders">{t('tree.choose_folders')}</a>
		</div>
	{:else}
		<div class="card tree">
			<div class="head" aria-hidden="true">
				<span>{t('tree.col.name')}</span>
				<span class="r">{t('tree.col.size')}</span>
				<span class="r">{t('tree.col.files')}</span>
				<span>{t('tree.col.dup')}</span>
			</div>
			<ul>
				{#each machines as m (m.name + m.remote)}
					<IndexTree
						kind="machine"
						name={m.remote ? m.name : t('tree.this_machine', { name: m.name })}
						bytes={sum(m.volumes, (v) => v.bytes)}
						files={sum(m.volumes, (v) => v.files)}
						dup={sum(m.volumes, (v) => v.dup_bytes)}
						parentBytes={machines.length > 1 ? total : null}
						{order}
						expandable
						initiallyOpen
					>
						{#snippet children(depth)}
							{#each m.volumes as v (v.id)}
								<IndexTree
									kind="volume"
									name={label(v)}
									title={v.mount_hint ?? undefined}
									bytes={v.bytes}
									files={v.files}
									dup={v.dup_bytes}
									parentBytes={sum(m.volumes, (x) => x.bytes)}
									{depth}
									{order}
									node={v.root_entry}
									volume={v.id}
									offline={!v.online}
								/>
							{/each}
						{/snippet}
					</IndexTree>
				{/each}
			</ul>
		</div>
		<p class="legend sub">
			<span class="sw size"></span>{t('tree.legend_size')}
			<span class="sw dup"></span>{t('tree.legend_dup')}
			<span class="dots">⋯</span>{t('explore.legend_actions')}
			· <a href="/cleanup/empty">{t('nav.empty')}</a>
		</p>
	{/if}
</div>

<style>
	.sizes {
		padding: 12px 16px;
	}
	.top {
		display: flex;
		justify-content: space-between;
		align-items: flex-start;
		gap: 16px;
		flex-wrap: wrap;
	}
	.seg {
		display: inline-flex;
		border: 1px solid var(--border);
		border-radius: 8px;
		overflow: hidden;
	}
	.seg button {
		border: none;
		border-radius: 0;
		background: var(--surface);
		padding: 6px 12px;
		color: var(--muted);
	}
	.seg button + button {
		border-inline-start: 1px solid var(--border);
	}
	.seg button.on {
		background: var(--accent-soft);
		color: var(--accent);
		font-weight: 600;
	}
	.tree {
		padding: 6px 4px;
	}
	ul {
		list-style: none;
		margin: 0;
		padding: 0;
	}
	.head {
		display: grid;
		grid-template-columns: minmax(0, 1fr) 90px 90px minmax(150px, 230px);
		gap: 12px;
		padding: 4px 12px 8px;
		border-bottom: 1px solid var(--border);
		margin-bottom: 4px;
		font-size: 12px;
		font-weight: 600;
		color: var(--muted);
		text-transform: uppercase;
		letter-spacing: 0.03em;
	}
	.head .r {
		text-align: end;
	}
	.empty {
		padding: 24px;
		text-align: center;
	}
	.legend {
		display: flex;
		align-items: center;
		gap: 6px;
		margin-top: 10px;
		font-size: 12.5px;
	}
	.sw {
		display: inline-block;
		width: 14px;
		height: 8px;
		border-radius: 3px;
	}
	.sw.size {
		background: color-mix(in srgb, var(--ok, #178a4c) 35%, transparent);
	}
	.dots {
		margin-inline-start: 10px;
		font-weight: 700;
	}
	.sw.dup {
		background: var(--dup);
		margin-inline-start: 10px;
	}
	@media (max-width: 700px) {
		.head {
			grid-template-columns: minmax(0, 1fr) 80px minmax(90px, 120px);
		}
		.head span:nth-child(3) {
			display: none;
		}
	}
</style>
