import { detect, setLang } from '#lib/i18n.svelte.ts';

// The UI is a client-side SPA served by the hub.
export const ssr = false;
export const prerender = false;

// Pick the interface language before the first render.
export async function load() {
	await setLang(detect());
}
