// "Show in the file manager": on the hub's own machine the hub opens it;
// elsewhere (hub reached over the network, file on another machine) the path
// is copied instead.

import { api } from '#lib/api.ts';
import { toast } from '#lib/cart.svelte.ts';
import { t } from '#lib/i18n.svelte.ts';

let can: Promise<boolean> | null = null;

/** The hub can open its file manager in front of this browser's user. */
export function canReveal(): Promise<boolean> {
	can ??= api.config().then(
		(c) => c.reveal === true,
		() => false
	);
	return can;
}

async function copy(text: string): Promise<boolean> {
	try {
		await navigator.clipboard.writeText(text);
		return true;
	} catch {
		// Not a secure context (hub reached over plain HTTP on the network).
		const area = document.createElement('textarea');
		area.value = text;
		area.style.position = 'fixed';
		area.style.opacity = '0';
		document.body.append(area);
		area.select();
		const ok = document.execCommand('copy');
		area.remove();
		return ok;
	}
}

export async function copyPath(path: string) {
	if (await copy(path)) toast(t('reveal.copied', { path }));
	else toast(t('reveal.copy_failed'), true);
}

export async function reveal(path: string) {
	if (await canReveal()) {
		try {
			await api.reveal(path);
			return;
		} catch {
			// Not on this machine (another computer, the NAS, an unplugged
			// disk): the path is still useful.
		}
	}
	await copyPath(path);
}
