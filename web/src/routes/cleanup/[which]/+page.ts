import { redirect } from '@sveltejs/kit';
import type { PageLoad } from './$types';

const TABS = [
	'all',
	'folders',
	'near',
	'files',
	'photos',
	'versions',
	'big',
	'deleted',
	'empty'
] as const;

export const load: PageLoad = ({ params }) => {
	const which = TABS.find((x) => x === params.which);
	if (!which) redirect(307, '/cleanup');
	return { which };
};
