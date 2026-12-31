<script lang="ts">
	// What was put in the cart: checked, changed, then run from here.
	import { untrack } from 'svelte';
	import { api, type PlanGroup, type Settings } from '#lib/api.ts';
	import { cart, toast } from '#lib/cart.svelte.ts';
	import { bytes } from '#lib/format.ts';
	import { t, type Key } from '#lib/i18n.svelte.ts';
	import PathLabel from '#lib/components/PathLabel.svelte';

	let {
		settings,
		allowActions,
		running,
		onrun
	}: {
		settings: Settings | null;
		allowActions: boolean;
		/** A plan is running: this one has to wait. */
		running: boolean;
		onrun: () => Promise<void>;
	} = $props();

	const PAGE = 50;
	let groups = $state<PlanGroup[]>([]);
	let total = $state(0);
	let confirming = $state(false);

	const plan = $derived(cart.view?.plan ?? null);
	const checks = $derived(cart.view?.checks ?? null);

	async function loadGroups(more = false) {
		if (!plan) {
			groups = [];
			total = 0;
			return;
		}
		try {
			const v = await api.plan(plan.id, more ? groups.length : 0, PAGE);
			groups = more ? [...groups, ...v.groups] : v.groups;
			total = v.total_groups;
		} catch (e) {
			toast((e as Error).message, true);
		}
	}
	// Another cart, or groups added or taken out (here or in another tab).
	const version = $derived(`${plan?.id} ${plan?.groups} ${plan?.bytes}`);
	$effect(() => {
		void version;
		untrack(() => loadGroups());
	});

	async function keep(itemId: number) {
		if (!plan) return;
		try {
			await api.setKeeper(plan.id, itemId);
			await cart.refresh();
			await loadGroups();
		} catch (e) {
			toast((e as Error).message, true);
		}
	}
	async function clearAll() {
		try {
			await api.cartClear();
		} catch (e) {
			toast((e as Error).message, true);
		}
		await cart.refresh();
	}
	async function confirm() {
		confirming = false;
		await onrun();
	}
	/** A folder deleted with all it holds. */
	const whole = (g: PlanGroup) => g.kind === 'purge' && g.items.some((i) => i.is_dir);
	const kindLabel = (k: PlanGroup['kind']): Key =>
		k === 'twin'
			? 'cart.kind.twin'
			: k === 'included'
				? 'cart.kind.included'
				: k === 'purge'
					? 'cart.kind.purge'
					: k === 'similar'
						? 'cart.kind.similar'
						: 'cart.kind.dupe';
</script>

{#if plan && plan.groups > 0}
	<section class="top">
		<div class="card sum">
			<span class="big num">{bytes(plan.bytes)}</span>
			<span class="muted num"
				>{`${t('cart.groups', { n: plan.groups })} · ${t('cart.removals', { n: plan.removals })}`}</span
			>
			<p class="mode">
				{settings?.trash
					? t('cart.mode_trash')
					: settings?.quarantine_days
						? t('cart.mode', { days: settings.quarantine_days })
						: t('cart.mode_forever')}
			</p>
			{#if !allowActions}
				<p class="warn">{t('cart.actions_off')}</p>
			{/if}
			{#if confirming}
				<div class="confirm">
					<p>
						{t(settings?.trash ? 'cart.confirm_trash' : 'cart.confirm', {
							n: plan.removals,
							size: bytes(plan.bytes),
							disks: checks?.disks.length ?? 0
						})}
					</p>
					<button class="primary" onclick={confirm}>{t('cart.confirm_go')}</button>
					<button onclick={() => (confirming = false)}>{t('common.cancel')}</button>
				</div>
			{:else}
				<div class="acts">
					<button
						class="primary"
						disabled={!allowActions || running}
						onclick={() => (confirming = true)}
						>{t(settings?.trash ? 'cart.execute_trash' : 'cart.execute', {
							size: bytes(plan.bytes)
						})}</button
					>
					<button onclick={clearAll} disabled={running}>{t('cart.clear')}</button>
					<a href={api.planExportUrl(plan.id, 'csv')} download
						>{t('cart.export', { format: 'CSV' })}</a
					>
				</div>
			{/if}
		</div>
		{#if checks}
			<div class="card">
				<h3 class="first">{t('cart.checks')}</h3>
				<ul class="checks">
					{#if checks.purges > 0}
						<li class="bad">! {t('cart.check_purges', { n: checks.purges })}</li>
					{/if}
					{#if checks.folders > 0}
						<li class="bad">! {t('cart.check_folders', { n: checks.folders })}</li>
					{/if}
					{#if checks.purges + checks.folders === 0}
						<li class="ok">✓ {t('cart.check_keep')}</li>
					{/if}
					{#if checks.purges + checks.folders < plan.groups}<li class="ok">
							✓ {t('cart.check_bytes')}
						</li>{/if}
					{#if checks.offline > 0}
						<li class="bad">! {t('cart.check_offline', { n: checks.offline })}</li>
					{/if}
					{#if checks.kept_on_removable > 0}
						<li class="bad">! {t('cart.check_removable', { n: checks.kept_on_removable })}</li>
					{/if}
				</ul>
				<h3>{t('cart.by_disk')}</h3>
				{#each checks.disks as d (d.volume_id)}
					<div class="disk">
						<span
							>{d.volume} <small>· {d.node}{d.online ? '' : ` · ${t('home.offline')}`}</small></span
						>
						<b class="num">{bytes(d.bytes)}</b>
					</div>
				{/each}
			</div>
		{/if}
	</section>

	<section>
		<h3>{t('cart.contents')}</h3>
		{#each groups as g (g.grp)}
			<article class="card grp">
				<div class="gh">
					<span class={['badge', g.kind === 'purge' && 'purge']}
						>{t(whole(g) ? 'cart.kind.folder' : kindLabel(g.kind))}</span
					>
					<span class="dup num"
						>{bytes(g.items.filter((i) => i.op !== 'keep').reduce((a, i) => a + i.bytes, 0))}</span
					>
					<button class="link" onclick={() => cart.remove(g.grp)}>{t('cart.remove')}</button>
				</div>
				{#if g.kind === 'purge'}<p class="nokeep">
						{t(whole(g) ? 'cart.folder_gone' : 'cart.no_copy_kept')}
					</p>{/if}
				<ul>
					{#each g.items as it (it.id)}
						<li class={it.op === 'keep' ? 'kept' : 'gone'}>
							<span class="tag">{it.op === 'keep' ? t('cart.kept') : t('cart.removed')}</span>
							<PathLabel path={it.path} online={true} />
							{#if it.op === 'keep' && it.reason}
								<small class="why">{t(`reason.${it.reason}` as Key)}</small>
							{/if}
							{#if it.op !== 'keep' && g.kind !== 'included' && g.kind !== 'purge'}
								<button class="link" onclick={() => keep(it.id)}>{t('cart.keep_this')}</button>
							{/if}
						</li>
					{/each}
				</ul>
			</article>
		{/each}
		{#if groups.length < total}
			<button onclick={() => loadGroups(true)}
				>{t('cart.more', { n: total - groups.length })}</button
			>
		{/if}
	</section>
{/if}

<style>
	h3.first {
		margin-top: 0;
	}
	section {
		margin-bottom: 12px;
	}
	h3 {
		font-size: 13px;
		margin: 14px 0 4px;
		color: var(--muted);
	}
	.muted {
		color: var(--muted);
	}
	.top {
		display: grid;
		grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
		gap: 16px;
	}
	@media (max-width: 800px) {
		.top {
			grid-template-columns: 1fr;
		}
	}
	.sum {
		display: flex;
		flex-direction: column;
		gap: 4px;
	}
	.big {
		font-size: 44px;
		font-weight: 800;
		line-height: 1.05;
	}
	.mode {
		font-size: 13px;
		color: var(--muted);
		margin: 6px 0 0;
	}
	.warn {
		color: var(--dup);
		font-size: 13px;
		margin: 6px 0 0;
	}
	.acts,
	.confirm {
		display: flex;
		gap: 8px;
		flex-wrap: wrap;
		align-items: center;
		margin-top: 14px;
	}
	.confirm {
		background: var(--accent-soft);
		border-radius: 8px;
		padding: 10px 12px;
	}
	.confirm p {
		margin: 0 0 4px;
		width: 100%;
	}
	button.primary {
		background: var(--accent);
		border-color: var(--accent);
		color: #fff;
		font-weight: 600;
	}
	.checks {
		list-style: none;
		padding: 0;
		margin: 0;
		display: grid;
		gap: 4px;
		font-size: 13.5px;
	}
	.checks .ok {
		color: var(--ok);
	}
	.checks .bad {
		color: var(--dup);
	}
	.disk {
		display: flex;
		gap: 12px;
		align-items: center;
		justify-content: space-between;
		padding: 7px 0;
		border-top: 1px solid var(--border);
		font-size: 13.5px;
	}
	.disk small {
		color: var(--muted);
	}
	.grp {
		margin-bottom: 10px;
	}
	.badge.purge {
		color: #c92a2a;
		background: color-mix(in srgb, #e03131 12%, transparent);
	}
	.nokeep {
		margin: 4px 0;
		color: #c92a2a;
		font-size: 13px;
		font-weight: 600;
	}
	.gh {
		display: flex;
		gap: 10px;
		align-items: center;
		margin-bottom: 8px;
	}
	.gh .link {
		margin-inline-start: auto;
	}
	.grp ul {
		list-style: none;
		padding: 0;
		margin: 0;
		display: grid;
		gap: 4px;
	}
	.grp li {
		display: flex;
		gap: 8px;
		align-items: center;
		font-size: 13px;
	}
	.tag {
		font-size: 11.5px;
		font-weight: 700;
		border-radius: 5px;
		padding: 1px 7px;
		flex: none;
	}
	.kept .tag {
		background: color-mix(in srgb, var(--ok) 15%, transparent);
		color: var(--ok);
	}
	.gone .tag {
		background: var(--dup-soft);
		color: var(--dup);
	}
	.link {
		background: none;
		border: 0;
		color: var(--accent);
		cursor: pointer;
		font-size: 12.5px;
		padding: 2px 4px;
		white-space: nowrap;
	}
	.why {
		color: var(--muted);
		font-size: 12px;
		white-space: nowrap;
	}
	.grp li .link {
		margin-inline-start: auto;
	}
	.dup {
		color: var(--dup);
		font-weight: 600;
	}
</style>
