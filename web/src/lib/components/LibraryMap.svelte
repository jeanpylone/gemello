<script lang="ts">
	import { onMount, untrack } from 'svelte';
	import { api, type Place, type ShotFilter } from '#lib/api.ts';
	import { count } from '#lib/format.ts';
	import { locale, t } from '#lib/i18n.svelte.ts';

	/**
	 * Where photos were taken. The outlines of the countries come with
	 * Gemello: nothing is asked of a map service, places stay here.
	 * `onarea`: what the map shows (west, south, east, north).
	 */
	let { filter, onarea }: { filter: ShotFilter; onarea: (area: string) => void } = $props();

	let world = $state<{ land: string; borders: string } | null>(null);
	onMount(async () => {
		world = await (await fetch('/world.json')).json();
	});

	// Mercator, in degrees at the equator; y goes down.
	const yOf = (lat: number) => {
		const l = Math.max(-84, Math.min(84, lat));
		return (-Math.log(Math.tan(Math.PI / 4 + (l * Math.PI) / 360)) * 180) / Math.PI;
	};
	const latOf = (y: number) => (Math.atan(Math.exp((-y * Math.PI) / 180)) * 360) / Math.PI - 90;

	let w = $state(0);
	let h = $state(0);
	let cx = $state(0);
	let cy = $state(-20);
	/** Pixels per degree. */
	let k = $state(3);
	const MAX = 40_000;
	let places = $state<Place[]>([]);
	let ready = $state(false);

	const minK = $derived(Math.max(0.5, w / 360));
	const clampView = () => {
		k = Math.max(minK, Math.min(MAX, k));
		cx = Math.max(-180, Math.min(180, cx));
		cy = Math.max(-168, Math.min(168, cy));
	};
	const px = (lon: number) => (lon - cx) * k + w / 2;
	const py = (lat: number) => (yOf(lat) - cy) * k + h / 2;

	function fit(a: [number, number, number, number]) {
		const [x0, y0, x1, y1] = [a[0], yOf(a[3]), a[2], yOf(a[1])];
		cx = (x0 + x1) / 2;
		cy = (y0 + y1) / 2;
		k = Math.min((w * 0.7) / Math.max(x1 - x0, 0.005), (h * 0.7) / Math.max(y1 - y0, 0.005));
		clampView();
	}
	const view = () => {
		const f = (n: number) => n.toFixed(5);
		return [
			f(Math.max(-180, cx - w / 2 / k)),
			f(latOf(cy + h / 2 / k)),
			f(Math.min(180, cx + w / 2 / k)),
			f(latOf(cy - h / 2 / k))
		].join(',');
	};

	/** Only once: a resized window keeps what it shows. */
	const sized = $derived(w > 0 && h > 0);
	// First: everything, to choose where to look.
	let asked = 0;
	let fitted = '';
	$effect(() => {
		const f = { ...filter };
		const key = JSON.stringify(f);
		// The page passes the same filter again whenever it changes itself.
		if (!sized || key === fitted) return;
		fitted = key;
		const mine = ++asked;
		untrack(async () => {
			ready = false;
			const all = await api.places(f, 90);
			if (mine !== asked) return;
			if (all.length) {
				fit([
					Math.min(...all.map((p) => p.area[0])),
					Math.min(...all.map((p) => p.area[1])),
					Math.max(...all.map((p) => p.area[2])),
					Math.max(...all.map((p) => p.area[3]))
				]);
			}
			ready = true;
		});
	});
	// Then what is in view, once it stops moving.
	$effect(() => {
		if (!ready) return;
		void [cx, cy, k, w, h];
		const area = view();
		const cell = 64 / k;
		const f = { ...untrack(() => filter), area };
		const timer = setTimeout(async () => {
			const mine = asked;
			const r = await api.places(f, cell);
			if (mine !== asked) return;
			places = r;
			onarea(area);
		}, 160);
		return () => clearTimeout(timer);
	});

	function zoom(by: number, x = w / 2, y = h / 2) {
		const [lon, my] = [cx + (x - w / 2) / k, cy + (y - h / 2) / k];
		k = Math.max(minK, Math.min(MAX, k * by));
		cx = lon - (x - w / 2) / k;
		cy = my - (y - h / 2) / k;
		clampView();
	}
	/** A round distance and its length on screen. */
	const scale = $derived.by(() => {
		const metres = (111_320 * Math.cos((latOf(cy) * Math.PI) / 180)) / k;
		const max = metres * 120;
		const ten = 10 ** Math.floor(Math.log10(max));
		const m = [5, 2, 1].find((x) => x * ten <= max)! * ten;
		const km = m >= 1000;
		return {
			width: m / metres,
			label: new Intl.NumberFormat(locale(), {
				style: 'unit',
				unit: km ? 'kilometer' : 'meter'
			}).format(km ? m / 1000 : m)
		};
	});
	/** The same place on a detailed map: only opened when asked. */
	const osm = $derived(
		`https://www.openstreetmap.org/#map=${Math.max(1, Math.min(19, Math.round(Math.log2((k * 360) / 256))))}/${latOf(cy).toFixed(5)}/${cx.toFixed(5)}`
	);
	let box = $state<HTMLDivElement>();
	$effect(() => {
		const el = box;
		if (!el) return;
		// Not passive: the page must not scroll too.
		const wheel = (e: WheelEvent) => {
			e.preventDefault();
			const r = el.getBoundingClientRect();
			zoom(
				Math.exp(-e.deltaY * (e.deltaMode ? 0.05 : 0.0015)),
				e.clientX - r.left,
				e.clientY - r.top
			);
		};
		el.addEventListener('wheel', wheel, { passive: false });
		return () => el.removeEventListener('wheel', wheel);
	});
	let drag: { x: number; y: number } | null = null;
	function down(e: PointerEvent) {
		if ((e.target as HTMLElement).closest('button, a')) return;
		drag = { x: e.clientX, y: e.clientY };
		box?.setPointerCapture(e.pointerId);
	}
	function move(e: PointerEvent) {
		if (!drag) return;
		cx -= (e.clientX - drag.x) / k;
		cy -= (e.clientY - drag.y) / k;
		drag = { x: e.clientX, y: e.clientY };
		clampView();
	}
	function key(e: KeyboardEvent) {
		if (e.target !== box) return;
		const step = 60 / k;
		if (e.key === 'ArrowLeft') cx -= step;
		else if (e.key === 'ArrowRight') cx += step;
		else if (e.key === 'ArrowUp') cy -= step;
		else if (e.key === 'ArrowDown') cy += step;
		else if (e.key === '+' || e.key === '=') zoom(1.6);
		else if (e.key === '-') zoom(1 / 1.6);
		else return;
		e.preventDefault();
		clampView();
	}
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div
	class="map"
	dir="ltr"
	bind:this={box}
	bind:clientWidth={w}
	bind:clientHeight={h}
	role="application"
	aria-label={t('library.map')}
	tabindex="0"
	onpointerdown={down}
	onpointermove={move}
	onpointerup={() => (drag = null)}
	onpointercancel={() => (drag = null)}
	ondblclick={(e) => {
		const r = box!.getBoundingClientRect();
		zoom(2, e.clientX - r.left, e.clientY - r.top);
	}}
	onkeydown={key}
>
	{#if world && w}
		<svg width={w} height={h} aria-hidden="true">
			<g transform="translate({w / 2 - cx * k} {h / 2 - cy * k}) scale({k / 100})">
				<path class="land" d={world.land} />
				<path class="border" d={world.borders} />
			</g>
		</svg>
	{/if}
	{#each places as p (p.entry_id)}
		<button
			class="spot"
			style:left="{px(p.lon)}px"
			style:top="{py(p.lat)}px"
			title={t('library.n_here', { n: p.count })}
			aria-label={t('library.n_here', { n: p.count })}
			onclick={() => fit(p.area)}
		>
			<img src={api.thumbUrl(p.entry_id)} alt="" loading="lazy" draggable="false" />
			{#if p.count > 1}<span>{count(p.count)}</span>{/if}
		</button>
	{/each}
	<div class="zoom">
		<button onclick={() => zoom(1.6)} aria-label={t('library.zoom_in')}>+</button>
		<button onclick={() => zoom(1 / 1.6)} aria-label={t('library.zoom_out')}>−</button>
	</div>
	{#if w}<div class="scale" style:width="{scale.width}px">{scale.label}</div>{/if}
	{#if k > 60}<a class="osm" href={osm} target="_blank" rel="noopener noreferrer"
			>{t('library.osm')} ↗</a
		>{/if}
</div>

<style>
	.map {
		position: relative;
		height: min(56vh, 520px);
		border: 1px solid var(--border);
		border-radius: var(--radius);
		overflow: hidden;
		background: var(--accent-soft);
		cursor: grab;
		touch-action: none;
		user-select: none;
	}
	.map:active {
		cursor: grabbing;
	}
	svg {
		display: block;
	}
	.land {
		fill: var(--surface);
		stroke: var(--muted);
		stroke-width: 0.6px;
		vector-effect: non-scaling-stroke;
	}
	.border {
		fill: none;
		stroke: var(--border);
		stroke-width: 1px;
		vector-effect: non-scaling-stroke;
	}
	.spot {
		position: absolute;
		width: 46px;
		height: 46px;
		margin: -23px 0 0 -23px;
		padding: 0;
		border: 2px solid #fff;
		border-radius: 8px;
		background: var(--tile);
		box-shadow: 0 1px 5px rgb(0 0 0 / 45%);
		cursor: pointer;
	}
	.spot:hover,
	.spot:focus-visible {
		z-index: 2;
		border-color: var(--accent);
	}
	.spot img {
		width: 100%;
		height: 100%;
		object-fit: cover;
		border-radius: 6px;
		display: block;
	}
	.spot span {
		position: absolute;
		top: -9px;
		right: -9px;
		padding: 1px 6px;
		border-radius: 9px;
		background: var(--accent);
		color: #fff;
		font-size: 11px;
		font-weight: 700;
	}
	.scale {
		position: absolute;
		left: 12px;
		bottom: 10px;
		border: 1.5px solid var(--text);
		border-top: none;
		font-size: 11px;
		text-align: center;
		pointer-events: none;
	}
	.osm {
		position: absolute;
		right: 10px;
		bottom: 8px;
		padding: 2px 8px;
		border-radius: 6px;
		background: var(--surface);
		font-size: 12px;
	}
	.zoom {
		position: absolute;
		right: 10px;
		top: 10px;
		display: grid;
		gap: 4px;
	}
	.zoom button {
		width: 32px;
		height: 32px;
		padding: 0;
		font-size: 18px;
		line-height: 1;
	}
</style>
