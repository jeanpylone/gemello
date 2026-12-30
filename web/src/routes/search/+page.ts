import { redirect } from '@sveltejs/kit';
import type { PageLoad } from './$types';

// An address of earlier versions.
export const load: PageLoad = ({ url }) => {
	const q = url.searchParams.get('q');
	redirect(307, q ? `/files?${new URLSearchParams({ q })}` : '/files');
};
