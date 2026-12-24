// The cart, shared by the header, the cards and the cart page.

import { api, type Addition, type CartView } from '#lib/api.ts';
import { bytes } from '#lib/format.ts';
import { t } from '#lib/i18n.svelte.ts';

let view = $state<CartView | null>(null);
let entries = $state(new Set<number>());

/** Short messages at the bottom of the screen. */
let toasts = $state<{ id: number; text: string; error: boolean }[]>([]);
let nextToast = 0;

export function toast(text: string, error = false) {
	const id = ++nextToast;
	toasts.push({ id, text, error });
	setTimeout(() => (toasts = toasts.filter((x) => x.id !== id)), error ? 7000 : 3500);
}

export const cart = {
	get view() {
		return view;
	},
	get count() {
		return view?.plan?.groups ?? 0;
	},
	get bytes() {
		return view?.plan?.bytes ?? 0;
	},
	get toasts() {
		return toasts;
	},
	/** One of these entries is already in the cart. */
	has(ids: number[]): boolean {
		return ids.some((id) => entries.has(id));
	},
	async refresh() {
		try {
			view = await api.cart();
			entries = new Set(view.entries);
		} catch {
			/* the header shows the last known state */
		}
	},
	async add(a: Addition): Promise<boolean> {
		try {
			const r = await api.cartAdd(a);
			await cart.refresh();
			if (r.added) toast(t('cart.added', { size: bytes(r.bytes) }));
			else toast(t('cart.not_added', { reason: r.reason ?? '' }), true);
			return r.added;
		} catch (e) {
			toast((e as Error).message, true);
			return false;
		}
	},
	async remove(grp: number) {
		try {
			await api.cartRemove(grp);
		} catch (e) {
			toast((e as Error).message, true);
		}
		await cart.refresh();
	}
};
