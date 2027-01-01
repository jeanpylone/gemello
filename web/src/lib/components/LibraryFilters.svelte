<script lang="ts">
	import type { DiskCount, FormatCount, ShotFilter } from '#lib/api.ts';
	import { bytes, count, duration } from '#lib/format.ts';
	import { locale, t, type Key } from '#lib/i18n.svelte.ts';

	/**
	 * Criteria of the library that add up: weight, definition, duration,
	 * format, disk... `set` changes the address, where they are kept.
	 */
	let {
		tab,
		filter,
		formats,
		disks,
		total,
		set
	}: {
		tab: 'photos' | 'music' | 'videos';
		filter: ShotFilter;
		formats: FormatCount[];
		disks: DiskCount[];
		total: number | undefined;
		set: (changes: Record<string, string | null>) => void;
	} = $props();

	type Range = {
		label: Key;
		min: 'min_size' | 'min_pixels' | 'min_side' | 'min_seconds';
		max: 'max_size' | 'max_pixels' | 'max_side' | 'max_seconds';
		steps: number[];
		show: (n: number) => string;
	};
	const KB = 1024;
	const MB = 1024 * KB;
	const GB = 1024 * MB;
	const SIDES: Record<number, string> = {
		640: '480p',
		1280: '720p',
		1920: '1080p',
		2560: '1440p',
		3840: '4K',
		7680: '8K'
	};
	const size = (steps: number[]): Range => ({
		label: 'library.weight',
		min: 'min_size',
		max: 'max_size',
		steps,
		show: bytes
	});
	const length = (steps: number[]): Range => ({
		label: 'library.length',
		min: 'min_seconds',
		max: 'max_seconds',
		steps,
		show: duration
	});
	const ranges = $derived<Range[]>(
		tab === 'photos'
			? [
					size([100 * KB, 500 * KB, MB, 2 * MB, 5 * MB, 10 * MB, 20 * MB, 50 * MB, 100 * MB]),
					{
						label: 'library.definition',
						min: 'min_pixels',
						max: 'max_pixels',
						steps: [0.5, 1, 2, 5, 8, 12, 20, 40, 100].map((n) => n * 1e6),
						show: (n) => `${(n / 1e6).toLocaleString(locale())} MP`
					}
				]
			: tab === 'videos'
				? [
						size([MB, 10 * MB, 50 * MB, 100 * MB, 500 * MB, GB, 2 * GB, 5 * GB, 10 * GB]),
						{
							label: 'library.definition',
							min: 'min_side',
							max: 'max_side',
							steps: Object.keys(SIDES).map(Number),
							show: (n) => SIDES[n] ?? `${n} px`
						},
						length([5, 10, 30, 60, 300, 600, 1800, 3600, 7200])
					]
				: [
						size([500 * KB, MB, 3 * MB, 5 * MB, 10 * MB, 20 * MB, 50 * MB, 100 * MB]),
						length([10, 30, 60, 120, 300, 600, 1200, 3600])
					]
	);
	const diskName = (id: number) => disks.find((d) => d.id === id)?.name ?? `#${id}`;
	const formatName = (f: string) => f.toUpperCase() || t('library.unknown');

	/** What is asked, each with how to take it back. */
	const active = $derived.by(() => {
		const out: { text: string; keys: string[] }[] = [];
		for (const r of ranges) {
			const [a, b] = [filter[r.min], filter[r.max]];
			if (a === undefined && b === undefined) continue;
			const says =
				a !== undefined && b !== undefined
					? `${r.show(a)} – ${r.show(b)}`
					: a !== undefined
						? `≥ ${r.show(a)}`
						: `≤ ${r.show(b!)}`;
			out.push({ text: `${t(r.label)} ${says}`, keys: [r.min, r.max] });
		}
		if (filter.format !== undefined)
			out.push({ text: formatName(filter.format), keys: ['format'] });
		if (filter.disk !== undefined) out.push({ text: diskName(filter.disk), keys: ['disk'] });
		if (filter.dup !== undefined)
			out.push({ text: t(filter.dup ? 'library.dup_yes' : 'library.dup_no'), keys: ['dup'] });
		if (filter.dated !== undefined)
			out.push({
				text: t(filter.dated ? 'library.dated_yes' : 'library.dated_no'),
				keys: ['dated']
			});
		return out;
	});
	const without = (keys: string[]) => Object.fromEntries(keys.map((k) => [k, null]));
	let open = $state(false);
	const yes = (v: boolean | undefined) => (v === undefined ? '' : v ? '1' : '0');
</script>

<div class="bar">
	<button class="toggle" aria-expanded={open} aria-controls="lf" onclick={() => (open = !open)}
		>{t('library.filters')}{#if active.length}<span class="n">{active.length}</span>{/if}
		<span aria-hidden="true">{open ? '▴' : '▾'}</span></button
	>
	{#each active as a (a.keys[0])}
		<button class="chip" title={t('library.filter_remove')} onclick={() => set(without(a.keys))}
			>{a.text} <span aria-hidden="true">×</span></button
		>
	{/each}
	{#if active.length}
		<button class="link" onclick={() => set(without(active.flatMap((a) => a.keys)))}
			>{t('library.filters_clear')}</button
		>
		{#if total !== undefined}
			<span class="muted">{t('common.files', { n: total })}</span>
		{/if}
	{/if}
</div>
{#if open}
	<div class="panel" id="lf">
		{#each ranges as r (r.min)}
			<fieldset>
				<legend>{t(r.label)}</legend>
				<select
					aria-label="{t(r.label)} – {t('library.from')}"
					value={String(filter[r.min] ?? '')}
					onchange={(e) => set({ [r.min]: e.currentTarget.value || null })}
				>
					<option value="">{t('library.from')}…</option>
					{#each r.steps as s (s)}
						<option value={String(s)} disabled={s > (filter[r.max] ?? Infinity)}
							>≥ {r.show(s)}</option
						>
					{/each}
				</select>
				<select
					aria-label="{t(r.label)} – {t('library.to')}"
					value={String(filter[r.max] ?? '')}
					onchange={(e) => set({ [r.max]: e.currentTarget.value || null })}
				>
					<option value="">{t('library.to')}…</option>
					{#each r.steps as s (s)}
						<option value={String(s)} disabled={s < (filter[r.min] ?? 0)}>≤ {r.show(s)}</option>
					{/each}
				</select>
			</fieldset>
		{/each}
		<label
			>{t('library.format')}
			<select
				value={filter.format ?? '*'}
				onchange={(e) =>
					set({ format: e.currentTarget.value === '*' ? null : e.currentTarget.value })}
			>
				<option value="*">{t('library.any')}</option>
				{#if filter.format !== undefined && !formats.some((f) => f.format === filter.format)}
					<option value={filter.format}>{formatName(filter.format)} (0)</option>
				{/if}
				{#each formats as f (f.format)}
					<option value={f.format}>{formatName(f.format)} ({count(f.count)})</option>
				{/each}
			</select></label
		>
		<label
			>{t('local.volume')}
			<select
				value={String(filter.disk ?? '')}
				onchange={(e) => set({ disk: e.currentTarget.value || null })}
			>
				<option value="">{t('library.any')}</option>
				{#if filter.disk !== undefined && !disks.some((d) => d.id === filter.disk)}
					<option value={String(filter.disk)}>{diskName(filter.disk)} (0)</option>
				{/if}
				{#each disks as d (d.id)}
					<option value={String(d.id)}>{d.name} ({count(d.count)})</option>
				{/each}
			</select></label
		>
		<label
			>{t('library.copies')}
			<select value={yes(filter.dup)} onchange={(e) => set({ dup: e.currentTarget.value || null })}>
				<option value="">{t('library.any')}</option>
				<option value="1">{t('library.dup_yes')}</option>
				<option value="0">{t('library.dup_no')}</option>
			</select></label
		>
		{#if tab !== 'music'}
			<label
				>{t('library.dated')}
				<select
					value={yes(filter.dated)}
					onchange={(e) => set({ dated: e.currentTarget.value || null })}
				>
					<option value="">{t('library.any')}</option>
					<option value="1">{t('library.dated_yes')}</option>
					<option value="0">{t('library.dated_no')}</option>
				</select></label
			>
		{/if}
		<p class="muted">{t('library.filters_note')}</p>
	</div>
{/if}

<style>
	.bar {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 6px 8px;
		margin-bottom: 12px;
		font-size: 13px;
	}
	.toggle {
		padding: 5px 12px;
		font-size: 13px;
	}
	.n {
		margin-inline-start: 6px;
		padding: 0 6px;
		border-radius: 8px;
		background: var(--accent);
		color: #fff;
		font-size: 11px;
	}
	.chip {
		border: none;
		border-radius: 12px;
		padding: 4px 10px;
		font-size: 12.5px;
		background: var(--accent-soft);
		color: var(--accent);
	}
	.link {
		background: none;
		border: none;
		padding: 4px;
		font-size: 13px;
		color: var(--accent);
	}
	.muted {
		color: var(--muted);
	}
	.panel {
		display: flex;
		flex-wrap: wrap;
		gap: 12px 20px;
		margin-bottom: 14px;
		padding: 14px 16px;
		border: 1px solid var(--border);
		border-radius: var(--radius);
		background: var(--surface);
		font-size: 13px;
	}
	fieldset {
		border: none;
		margin: 0;
		padding: 0;
		min-width: 0;
	}
	legend,
	label {
		padding: 0;
		color: var(--muted);
	}
	legend {
		margin-bottom: 4px;
	}
	label {
		display: flex;
		flex-direction: column;
		gap: 4px;
	}
	select {
		max-width: 240px;
	}
	.panel p {
		flex-basis: 100%;
		margin: 0;
		font-size: 12px;
	}
</style>
