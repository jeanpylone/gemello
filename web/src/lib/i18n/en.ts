// English messages: the reference for every other language.
// Sections are kept in separate files under en/ and merged here.

import browse from './en/browse.ts';
import cart from './en/cart.ts';
import rules from './en/rules.ts';
import common from './en/common.ts';
import folders from './en/folders.ts';
import home from './en/home.ts';
import plans from './en/plans.ts';
import similar from './en/similar.ts';
import tools from './en/tools.ts';
import triage from './en/triage.ts';
import explore from './en/explore.ts';
import sources from './en/sources.ts';
import tagsMsgs from './en/tags.ts';
import deletedMsgs from './en/deleted.ts';
import bigMsgs from './en/big.ts';
import filesMsgs from './en/files.ts';
import cleanupMsgs from './en/cleanup.ts';
import integrityMsgs from './en/integrity.ts';
import opsMsgs from './en/ops.ts';

const en = {
	...common,
	...browse,
	...cart,
	...rules,
	...folders,
	...home,
	...plans,
	...similar,
	...tools,
	...triage,
	...explore,
	...sources,
	...tagsMsgs,
	...deletedMsgs,
	...bigMsgs,
	...filesMsgs,
	...cleanupMsgs,
	...integrityMsgs,
	...opsMsgs
};

export type Key = keyof typeof en;
export default en as Record<Key, string | ({ other: string } & Record<string, string>)>;
