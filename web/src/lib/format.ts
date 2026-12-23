// Number, size and time formatting in the interface language (Intl).

import { isRtl, locale, t } from '#lib/i18n.svelte.ts';

/** Keeps "3.7 MiB" in reading order inside right-to-left text. */
function ltr(s: string): string {
	return isRtl() ? `\u2066${s}\u2069` : s;
}

const UNITS = ['B', 'KiB', 'MiB', 'GiB', 'TiB', 'PiB'];

function num(v: number, digits = 0): string {
	return v.toLocaleString(locale(), {
		minimumFractionDigits: digits,
		maximumFractionDigits: digits
	});
}

export function bytes(n: number): string {
	if (n < 1024) return ltr(`${num(n)} B`);
	let v = n;
	let u = 0;
	while (v >= 1024 && u < UNITS.length - 1) {
		v /= 1024;
		u++;
	}
	return ltr(`${num(v, v < 10 ? 1 : 0)} ${UNITS[u]}`);
}

export function count(n: number): string {
	return n.toLocaleString(locale());
}

export function percent(part: number, total: number): string {
	const p = total ? part / total : 0;
	const digits = p > 0 && p < 0.01 ? 1 : 0;
	return p.toLocaleString(locale(), {
		style: 'percent',
		minimumFractionDigits: digits,
		maximumFractionDigits: digits
	});
}

/** "3 minutes ago", in the interface language. */
export function ago(secs: number | null): string {
	if (!secs) return t('common.never');
	const d = Date.now() / 1000 - secs;
	// Past ("3 minutes ago") or future ("in 3 minutes").
	const [a, sign] = [Math.abs(d), d >= 0 ? -1 : 1];
	const rtf = new Intl.RelativeTimeFormat(locale(), { numeric: 'auto' });
	if (a < 90) return rtf.format(0, 'second');
	if (a < 3600) return rtf.format(sign * Math.round(a / 60), 'minute');
	if (a < 86400) return rtf.format(sign * Math.round(a / 3600), 'hour');
	return rtf.format(sign * Math.round(a / 86400), 'day');
}

/** Splits a path into its parent and last component, for two-tone display. */
export function splitPath(p: string): [string, string] {
	const i = p.lastIndexOf('/');
	return i < 0 ? ['', p] : [p.slice(0, i + 1), p.slice(i + 1)];
}

/** "5 min", "2.5 h": a duration in the interface language. */
export function duration(secs: number): string {
	const unit = (value: number, u: string, digits = 0) =>
		value.toLocaleString(locale(), {
			style: 'unit',
			unit: u,
			unitDisplay: 'short',
			maximumFractionDigits: digits
		});
	if (secs < 60) return unit(Math.round(secs), 'second');
	if (secs < 3600) return unit(Math.round(secs / 60), 'minute');
	if (secs < 86400) return unit(secs / 3600, 'hour', 1);
	return unit(secs / 86400, 'day', 1);
}

export function time(secs: number): string {
	return new Date(secs * 1000).toLocaleString(locale());
}
