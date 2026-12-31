// File operations from any page: queued on the hub, followed on Operations.

import { api, type NewOp } from '#lib/api.ts';
import { toast } from '#lib/cart.svelte.ts';
import { t } from '#lib/i18n.svelte.ts';

let allowed: Promise<boolean> | null = null;

/** Operations can run (hub started with --allow-actions). */
export function opsAllowed(): Promise<boolean> {
	allowed ??= api.config().then(
		(c) => c.allow_actions,
		() => false
	);
	return allowed;
}

/** Queues an operation and says so; `then` runs once it is finished (`whole`: all of it done). */
export const queueOp = (op: NewOp, then?: () => void) => queueWith(() => api.addOp(op), then);

export async function queueWith(add: () => Promise<number>, then?: (whole: boolean) => void) {
	try {
		const id = await add();
		toast(t('ops.queued'));
		// Follow it a little: most operations take a moment.
		for (let i = 0; i < 60; i++) {
			await new Promise((r) => setTimeout(r, 1000));
			const v = await api.ops();
			const o = v.ops.find((x) => x.id === id);
			if (!o || o.status === 'queued' || o.status === 'running') continue;
			if (o.status === 'done') toast(o.message ?? t('ops.done_toast'), !!o.message);
			else toast(`${t('ops.failed_toast')}: ${o.message ?? ''}`, true);
			then?.(o.status === 'done' && !o.message);
			return;
		}
	} catch (e) {
		toast((e as Error).message, true);
	}
}
