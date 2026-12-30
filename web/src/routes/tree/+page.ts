import { redirect } from '@sveltejs/kit';
import type { PageLoad } from './$types';

// An address of earlier versions.
export const load: PageLoad = ({ url }) =>
	redirect(307, `/files?view=sizes&order=${url.searchParams.get('order') ?? 'size'}`);
