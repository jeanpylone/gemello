// Interface translations: a tiny reactive layer, no dependency.
//
// Messages live in `i18n/<lang>.ts` (English is the reference and the
// fallback; the other languages are loaded on demand). A message is either a
// string with `{param}` placeholders, or plural forms picked with
// Intl.PluralRules from the `n` parameter: { one: '{n} file', other: '{n} files' }.

import en, { type Key } from './i18n/en.ts';

export type { Key };
export type Plural = Partial<Record<Intl.LDMLPluralRule, string>> & { other: string };
export type Message = string | Plural;
/** A translation: any subset of the English keys (missing ones fall back). */
export type Messages = Partial<Record<Key, Message>>;
type Params = Record<string, string | number>;

/** The 16 interface languages, in their own names. */
export const LANGS = [
	{ code: 'en', name: 'English' },
	{ code: 'zh', name: '中文' },
	{ code: 'hi', name: 'हिन्दी' },
	{ code: 'es', name: 'Español' },
	{ code: 'fr', name: 'Français' },
	{ code: 'ar', name: 'العربية' },
	{ code: 'bn', name: 'বাংলা' },
	{ code: 'pt', name: 'Português' },
	{ code: 'ru', name: 'Русский' },
	{ code: 'ja', name: '日本語' },
	{ code: 'de', name: 'Deutsch' },
	{ code: 'id', name: 'Bahasa Indonesia' },
	{ code: 'tr', name: 'Türkçe' },
	{ code: 'ko', name: '한국어' },
	{ code: 'it', name: 'Italiano' },
	{ code: 'vi', name: 'Tiếng Việt' }
] as const;
export type Lang = (typeof LANGS)[number]['code'];

const RTL = new Set<string>(['ar']);
const STORE = 'gemello.lang';

const loaders = import.meta.glob<{ default: Messages }>(['./i18n/*.ts', '!./i18n/en.ts']);

const state = $state<{ lang: Lang; dict: Messages }>({ lang: 'en', dict: {} });
let plurals = new Intl.PluralRules('en');

/** The current language (reactive). */
export function lang(): Lang {
	return state.lang;
}

/** The interface reads right to left (reactive). */
export function isRtl(): boolean {
	return RTL.has(state.lang);
}

/** BCP 47 tag for Intl formatters (reactive). */
export function locale(): string {
	return state.lang === 'zh' ? 'zh-CN' : state.lang;
}

function isLang(code: string): code is Lang {
	return LANGS.some((l) => l.code === code);
}

/** Saved choice, else the first browser language we have, else English. */
export function detect(): Lang {
	try {
		const saved = localStorage.getItem(STORE);
		if (saved && isLang(saved)) return saved;
	} catch {
		// storage unavailable: fall through
	}
	for (const tag of navigator.languages ?? [navigator.language]) {
		const base = tag.toLowerCase().split('-')[0];
		if (isLang(base)) return base;
	}
	return 'en';
}

export async function setLang(code: Lang, remember = false): Promise<void> {
	let dict: Messages = {};
	if (code !== 'en') {
		const load = loaders[`./i18n/${code}.ts`];
		if (load) dict = (await load()).default;
	}
	plurals = new Intl.PluralRules(code);
	state.dict = dict;
	state.lang = code;
	document.documentElement.lang = code;
	document.documentElement.dir = RTL.has(code) ? 'rtl' : 'ltr';
	if (remember) {
		try {
			localStorage.setItem(STORE, code);
		} catch {
			// not remembered, fine
		}
	}
}

function render(msg: Message, params: Params | undefined, escape: boolean): string {
	let s: string;
	if (typeof msg === 'string') s = msg;
	else {
		const n = Number(params?.n ?? 0);
		s = msg[plurals.select(n)] ?? msg.other;
	}
	if (!params) return s;
	return s.replace(/\{(\w+)\}/g, (all, name: string) => {
		if (!(name in params)) return all;
		const v = params[name];
		const text = typeof v === 'number' ? v.toLocaleString(locale()) : v;
		return escape ? escapeHtml(text) : text;
	});
}

function lookup(key: Key): Message {
	return state.dict[key] ?? en[key];
}

/** Translated text (reactive: re-renders when the language changes). */
export function t(key: Key, params?: Params): string {
	return render(lookup(key), params, false);
}

/**
 * Translated text that may contain simple markup (`<code>`, `<em>`,
 * `<strong>`, `<br>`), for `{@html}`. Parameters are escaped.
 */
export function th(key: Key, params?: Params): string {
	return render(lookup(key), params, true);
}

function escapeHtml(s: string): string {
	return s.replace(
		/[&<>"']/g,
		(c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]!
	);
}
