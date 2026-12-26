// Tags, shared by every page that shows or sets them.

import { api, type Tag } from '#lib/api.ts';
import { t } from '#lib/i18n.svelte.ts';

let list = $state<Tag[]>([]);
let loading: Promise<void> | null = null;

/** Colours offered for new tags. */
export const COLORS = [
	'#7a5af5',
	'#d6336c',
	'#e8590c',
	'#f08c00',
	'#2b8a3e',
	'#1098ad',
	'#4263eb',
	'#868e96'
];

export const tags = {
	get list() {
		return list;
	},
	/** Loads the tags once (again with `force`). */
	load(force = false): Promise<void> {
		if (!loading || force)
			loading = api
				.tags()
				.then((v) => void (list = v))
				.catch(() => {
					loading = null;
				});
		return loading;
	},
	byId(id: number): Tag | undefined {
		return list.find((x) => x.id === id);
	},
	/** Its name, translated for built-in tags. */
	label(tag: Tag | undefined): string {
		if (!tag) return '?';
		if (tag.builtin === 'protected') return t('tag.protected');
		if (tag.builtin === 'keep') return t('tag.keep');
		return tag.name;
	},
	color(tag: Tag | undefined): string {
		if (tag?.color) return tag.color;
		if (tag?.builtin === 'protected') return '#2b8a3e';
		if (tag?.builtin === 'keep') return '#1c7ed6';
		return '#868e96';
	}
};
