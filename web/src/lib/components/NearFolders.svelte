<script lang="ts">
	import { api, type Near } from '#lib/api.ts';
	import { cart, toast } from '#lib/cart.svelte.ts';
	import { bytes, count, percent } from '#lib/format.ts';
	import { t } from '#lib/i18n.svelte.ts';
	import { opsAllowed, queueWith } from '#lib/ops.ts';
	import PathLabel from './PathLabel.svelte';

	/** Pairs of folders with most of their files in common. */
	const PAGE = 30;
	let pairs = $state<Near[] | null>(null);
	let total = $state(0);
	let failed = $state('');
	let loading = $state(false);
	/** Files can be copied (hub started with --allow-actions). */
	let copies = $state(false);
	opsAllowed().then((x) => (copies = x));
	/** Pairs being completed. */
	let busy = $state<string[]>([]);
	/** Said to be fine as they are, until the page is left. */
	let gone = $state<string[]>([]);

	async function load(more = false) {
		loading = true;
		try {
			const offset = more && pairs ? pairs.length : 0;
			const limit = more ? PAGE : Math.max(PAGE, pairs?.length ?? 0);
			const p = await api.near({ offset, limit });
			pairs = more && pairs ? [...pairs, ...p.items] : p.items;
			total = p.total;
			failed = '';
		} catch (e) {
			failed = (e as Error).message;
		}
		loading = false;
	}
	load();

	/** Never "100%" while something differs. */
	const share = (n: Near) => {
		const of = n.kind === 'inside' ? n.a_bytes : Math.max(n.a_bytes, n.b_bytes);
		const part = n.common_bytes / Math.max(1, of);
		return percent(n.only_a || n.only_b ? Math.min(part, 0.99) : 1, 1);
	};
	const sides = (n: Near) => [
		{
			me: n.a,
			other: n.b,
			files: n.a_files,
			size: n.a_bytes,
			only: n.only_a,
			more: n.only_a_bytes
		},
		{ me: n.b, other: n.a, files: n.b_files, size: n.b_bytes, only: n.only_b, more: n.only_b_bytes }
	];

	async function complete(n: Near, from: number, into: number) {
		busy = [...busy, n.key];
		await queueWith(
			() => api.nearComplete(from, into),
			(whole) => {
				// Known at once: the list itself follows with the next analysis.
				if (!whole) return;
				const [a, b] = from === n.a.entry_id ? (['a', 'b'] as const) : (['b', 'a'] as const);
				n[`${b}_files`] += n[`only_${a}`];
				n[`${b}_bytes`] += n[`only_${a}_bytes`];
				n.common_files += n[`only_${a}`];
				n.common_bytes += n[`only_${a}_bytes`];
				n[`only_${a}`] = n[`only_${a}_bytes`] = 0;
			}
		);
		busy = busy.filter((k) => k !== n.key);
	}
	async function dismiss(n: Near, yes: boolean) {
		try {
			await (yes ? api.notDuplicate(n.key) : api.undoNotDuplicate(n.key));
			gone = yes ? [...gone, n.key] : gone.filter((k) => k !== n.key);
		} catch (e) {
			toast((e as Error).message, true);
		}
	}
</script>

<p class="sub">{t('near.intro')}</p>
{#if failed}
	<p class="error" role="alert">{failed}</p>
{:else if !pairs}
	<p class="muted" role="status">{t('triage.loading')}</p>
{:else}
	<ul>
		{#each pairs as n (n.key)}
			{@const off = gone.includes(n.key)}
			<li class={['card', { off }]}>
				<div class="head">
					<b>{t(n.kind === 'inside' ? 'near.inside' : 'near.alike', { pc: share(n) })}</b>
					<span class="muted">{bytes(n.common_bytes)}</span>
					<span class="grow"></span>
					{#if off}
						<button class="link" onclick={() => dismiss(n, false)}>{t('triage.undo')}</button>
					{:else}
						<a href="/compare?a={n.a.entry_id}&b={n.b.entry_id}">{t('near.compare')}</a>
						<button class="link" onclick={() => dismiss(n, true)}>{t('triage.not_dup')}</button>
					{/if}
				</div>
				{#if !off}
					{#each sides(n) as s (s.me.entry_id)}
						<div class="side">
							<div class="what">
								<PathLabel path={s.me.path} online={s.me.online} />
								<span class="muted"
									>{t('cleanup.big_value', { n: s.files, size: bytes(s.size) })} ·
									{#if s.only}<span class="only"
											>{t('near.only', { n: s.only, size: bytes(s.more) })}</span
										>{:else}{t('near.all_there')}{/if}</span
								>
							</div>
							{#if !s.only}
								<button
									disabled={cart.has([s.me.entry_id, s.other.entry_id])}
									onclick={() =>
										cart.add({
											kind: 'included',
											dir: s.me.entry_id,
											container: s.other.entry_id
										})}>{t('near.remove')}</button
								>
							{:else if copies && s.me.online && s.other.online}
								<button
									disabled={busy.includes(n.key) || cart.has([s.me.entry_id, s.other.entry_id])}
									title={t('near.complete_hint')}
									onclick={() => complete(n, s.me.entry_id, s.other.entry_id)}
									>{t('near.complete')}</button
								>
							{/if}
						</div>
					{/each}
				{/if}
			</li>
		{:else}
			<li class="card muted">{t('near.none')}</li>
		{/each}
	</ul>
	{#if pairs.length < total}
		<button class="more" disabled={loading} onclick={() => load(true)}
			>{t('files.more', { n: count(Math.min(PAGE, total - pairs.length)) })}</button
		>
	{/if}
{/if}

<style>
	.sub,
	.muted {
		color: var(--muted);
	}
	.sub {
		margin: 0 0 16px;
		max-width: 75ch;
	}
	.error {
		color: var(--bad);
	}
	ul {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 12px;
	}
	li {
		padding: 12px 16px;
		min-width: 0;
	}
	.off {
		opacity: 0.6;
	}
	.head {
		display: flex;
		flex-wrap: wrap;
		align-items: baseline;
		gap: 4px 12px;
		font-size: 13px;
	}
	.head b {
		font-size: 15px;
	}
	.grow {
		flex: 1;
	}
	.side {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px 16px;
		margin-top: 10px;
		padding-top: 10px;
		border-top: 1px solid var(--border);
	}
	.what {
		flex: 1 1 320px;
		min-width: 0;
		display: grid;
		gap: 2px;
		font-size: 13px;
	}
	.only {
		color: var(--text);
		font-weight: 600;
	}
	.more {
		display: block;
		margin: 16px auto 0;
	}
</style>
