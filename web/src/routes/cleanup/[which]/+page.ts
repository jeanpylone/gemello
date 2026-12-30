import { redirect } from '@sveltejs/kit';
import type { TriageRequest } from '#lib/api.ts';
import type { PageLoad } from './$types';

const TABS = ['all', 'folders', 'files', 'photos', 'big', 'deleted', 'empty'] as const;

export const load: PageLoad = ({ params }) => {
	const which = TABS.find((x) => x === params.which);
	if (!which) redirect(307, '/cleanup');
	return { which: which satisfies TriageRequest['which'] | 'empty' };
};
