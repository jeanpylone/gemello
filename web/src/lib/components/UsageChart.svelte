<script lang="ts">
	import { api, type UsageHistory, type Volume } from '#lib/api.ts';
	import { bytes, count } from '#lib/format.ts';
	import { locale, t } from '#lib/i18n.svelte.ts';

	/** The space the files take, day after day. */
	let { volumes }: { volumes: Volume[] } = $props();

	let all = $state<UsageHistory[] | null>(null);
	api
		.usage()
		.then((h) => (all = h))
		.catch(() => {});
	let disk = $state(0);

	type Day = { day: number; bytes: number; files: number; dup: number; used: number | null };
	const known = $derived(
		volumes.filter((v) => all?.some((h) => h.volume_id === v.id && h.points.length))
	);
	/** One line per day; a disk not seen one day counts as the day before. */
	const days = $derived.by((): Day[] => {
		const kept = (all ?? []).filter((h) => !disk || h.volume_id === disk);
		const dates = [...new Set(kept.flatMap((h) => h.points.map((p) => p.day)))].sort(
			(a, b) => a - b
		);
		const at = kept.map(() => -1);
		return dates.map((day) => {
			const d: Day = { day, bytes: 0, files: 0, dup: 0, used: null };
			kept.forEach((h, i) => {
				while (h.points[at[i] + 1]?.day <= day) at[i]++;
				const p = h.points[at[i]];
				if (!p) return;
				d.bytes += p.bytes;
				d.files += p.files;
				d.dup += p.dup_bytes;
				if (disk) d.used = p.used;
			});
			return d;
		});
	});

	const name = (v: Volume) => v.label ?? v.mount_hint ?? v.fs_uuid;
	const date = (day: number, year = true) =>
		new Date(day * 86_400_000).toLocaleDateString(locale(), {
			timeZone: 'UTC',
			day: 'numeric',
			month: 'short',
			...(year ? { year: 'numeric' } : {})
		});

	const H = 190;
	const TOP = 12;
	const BOTTOM = 24;
	const LEFT = 72;
	let width = $state(700);
	const first = $derived(days[0]);
	const last = $derived(days[days.length - 1]);
	/** Round values around the data: 1, 2 or 5 times a power of two units. */
	const ticks = $derived.by(() => {
		const v = days.map((d) => d.bytes);
		const [lo, hi] = [Math.min(...v), Math.max(...v)];
		const span = Math.max(hi - lo, hi * 0.02, 1024);
		const unit = 1024 ** Math.floor(Math.log(span / 3) / Math.log(1024));
		const raw = span / 3 / unit;
		const mag = 10 ** Math.floor(Math.log10(raw));
		const step = unit * mag * ([1, 2, 5, 10].find((m) => m * mag >= raw) ?? 10);
		const from = Math.max(0, Math.floor((lo - (span - (hi - lo)) / 2) / step));
		const to = Math.max(from + 1, Math.ceil(hi / step));
		return Array.from({ length: to - from + 1 }, (_, i) => (from + i) * step);
	});
	const x = (day: number) =>
		LEFT + ((day - first.day) / Math.max(1, last.day - first.day)) * (width - LEFT - 14);
	const y = (b: number) =>
		H - BOTTOM - ((b - ticks[0]) / (ticks[ticks.length - 1] - ticks[0])) * (H - TOP - BOTTOM);
	const line = $derived(days.map((d) => `${x(d.day)},${y(d.bytes)}`).join(' '));

	let over = $state<number | null>(null);
	const hit = $derived(over === null ? null : (days[Math.min(over, days.length - 1)] ?? null));
	function move(e: PointerEvent) {
		const px = e.clientX - (e.currentTarget as Element).getBoundingClientRect().left;
		let best = 0;
		days.forEach((d, i) => {
			if (Math.abs(x(d.day) - px) < Math.abs(x(days[best].day) - px)) best = i;
		});
		over = best;
	}
	function key(e: KeyboardEvent) {
		const step = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0;
		if (!step) return;
		e.preventDefault();
		over = Math.max(0, Math.min(days.length - 1, (over ?? days.length - 1) + step));
	}
	const signed = (n: number) => `${n < 0 ? '−' : '+'}${bytes(Math.abs(n))}`;
</script>

{#if all && last}
	<section>
		<div class="title">
			<h2>{t('usage.title')}</h2>
			{#if known.length > 1}
				<select bind:value={disk} aria-label={t('home.disks')}>
					<option value={0}>{t('usage.all')}</option>
					{#each known as v (v.id)}<option value={v.id}>{name(v)}</option>{/each}
				</select>
			{/if}
		</div>
		<div class="card">
			{#if days.length < 2}
				<p class="muted">{t('usage.first', { size: bytes(last.bytes) })}</p>
			{:else}
				<p class="sum">
					<b class="num">{bytes(last.bytes)}</b>
					<span class="muted"
						>{t('usage.change', {
							size: signed(last.bytes - first.bytes),
							date: date(first.day)
						})}</span
					>
				</p>
				<div class="plot" bind:clientWidth={width} dir="ltr">
					<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
					<svg
						{width}
						height={H}
						role="img"
						aria-label={t('usage.title')}
						tabindex="0"
						onpointermove={move}
						onpointerleave={() => (over = null)}
						onblur={() => (over = null)}
						onkeydown={key}
					>
						{#each ticks as v (v)}
							<line class="grid" x1={LEFT} x2={width - 14} y1={y(v)} y2={y(v)} />
							<text x={LEFT - 8} y={y(v) + 4} text-anchor="end">{bytes(v)}</text>
						{/each}
						<text x={LEFT} y={H - 6}>{date(first.day)}</text>
						<text x={width - 14} y={H - 6} text-anchor="end">{date(last.day)}</text>
						<polyline points={line} />
						{#if hit}<line
								class="hair"
								x1={x(hit.day)}
								x2={x(hit.day)}
								y1={TOP}
								y2={H - BOTTOM}
							/>{/if}
						<circle cx={x((hit ?? last).day)} cy={y((hit ?? last).bytes)} r="4" />
					</svg>
					{#if hit}
						<div class="tip" style:left="{Math.min(Math.max(x(hit.day), 80), width - 80)}px">
							<b class="num">{bytes(hit.bytes)}</b>
							<span>{date(hit.day)} · {t('home.files', { n: hit.files })}</span>
						</div>
					{/if}
				</div>
				<details>
					<summary>{t('usage.table')}</summary>
					<div class="scroll">
						<table>
							<thead>
								<tr>
									<th>{t('files.col.date')}</th><th>{t('home2.files')}</th>
									<th>{t('files.col.size')}</th><th>{t('home2.duplicates')}</th>
									{#if disk}<th>{t('usage.used')}</th>{/if}
								</tr>
							</thead>
							<tbody>
								{#each [...days].reverse() as d (d.day)}
									<tr>
										<td>{date(d.day)}</td><td>{count(d.files)}</td>
										<td>{bytes(d.bytes)}</td><td>{bytes(d.dup)}</td>
										{#if disk}<td>{d.used === null ? '–' : bytes(d.used)}</td>{/if}
									</tr>
								{/each}
							</tbody>
						</table>
					</div>
				</details>
			{/if}
		</div>
	</section>
{/if}

<style>
	section {
		margin-bottom: 28px;
	}
	.title {
		display: flex;
		align-items: center;
		gap: 12px;
		margin-bottom: 10px;
	}
	h2 {
		font-size: 15px;
		margin: 0;
	}
	p {
		margin: 0;
	}
	.muted {
		color: var(--muted);
		font-size: 13px;
	}
	.sum b {
		font-size: 22px;
		margin-inline-end: 8px;
	}
	.plot {
		position: relative;
		margin-top: 8px;
		min-width: 0;
		overflow: hidden;
	}
	svg {
		display: block;
		touch-action: pan-y;
	}
	text {
		fill: var(--muted);
		font-size: 11.5px;
	}
	.grid {
		stroke: var(--border);
	}
	.hair {
		stroke: var(--muted);
	}
	polyline {
		fill: none;
		stroke: var(--accent);
		stroke-width: 2;
		stroke-linejoin: round;
		stroke-linecap: round;
	}
	circle {
		fill: var(--accent);
		stroke: var(--surface);
		stroke-width: 2;
	}
	.tip {
		position: absolute;
		top: 0;
		transform: translateX(-50%);
		padding: 4px 10px;
		border: 1px solid var(--border);
		border-radius: 8px;
		background: var(--surface);
		font-size: 12px;
		white-space: nowrap;
		pointer-events: none;
		display: grid;
	}
	.tip span {
		color: var(--muted);
	}
	summary {
		margin-top: 8px;
		color: var(--muted);
		font-size: 13px;
		cursor: pointer;
	}
	.scroll {
		max-height: 260px;
		overflow: auto;
	}
	table {
		border-collapse: collapse;
		font-size: 13px;
		font-variant-numeric: tabular-nums;
	}
	th,
	td {
		padding: 4px 14px 4px 0;
		text-align: start;
		border-bottom: 1px solid var(--border);
	}
</style>
