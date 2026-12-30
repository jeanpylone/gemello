import { redirect } from '@sveltejs/kit';
import type { PageLoad } from './$types';

// An address of earlier versions.
export const load: PageLoad = ({ params }) => redirect(307, `/operations/${params.id}`);
