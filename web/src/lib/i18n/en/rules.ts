// Folder roles, alerts, suggestions, recommendations and keep rules.
export default {
	'nav.rules': 'Folder roles',

	'role.sync': 'Sync',
	'role.backup': 'Backup',
	'role.reference': 'Reference',
	'role.important': 'Important',
	'role.transit': 'Transit',
	'role.archive': 'Archive',
	'role.sync_hint':
		'Kept identical to another folder by a sync tool (Qsync, Syncthing, Nextcloud…). Its duplicates are expected; Gemello warns when the two sides drift apart.',
	'role.backup_hint':
		'A copy of another folder. Never offered for removal; Gemello warns when files of the original are missing from it.',
	'role.reference_hint':
		'The source of truth: always kept, never removed. Copies elsewhere go first.',
	'role.important_hint':
		'Must exist in two places, one on another machine. Gemello warns about files with a single copy.',
	'role.transit_hint':
		'Downloads, Desktop, card imports: copies here are removed first. Gemello warns about files left here for more than 30 days.',
	'role.archive_hint':
		'An archive disk or folder: counts as a safety copy, never removed. Gemello warns when it holds the only copy of a file.',
	'role.peer_sync': 'Other side',
	'role.peer_backup': 'Original',

	'rules.title': 'Folder roles',
	'rules.intro':
		'Tell Gemello what your folders are for. Wanted duplicates (syncs, backups) leave the reclaimable figure, and Gemello watches over them.',
	'rules.roles': 'Folder roles',
	'rules.none': 'No folder has a role yet.',
	'rules.add': 'Give a folder a role',
	'rules.folder': 'Folder',
	'rules.role': 'Role',
	'rules.pick': 'Type part of a folder name…',
	'rules.no_match': 'No folder matches.',
	'rules.save': 'Save',
	'rules.remove': 'Remove',
	'rules.need_peer': 'Choose the other folder.',
	'rules.saved': 'Rule saved',
	'rules.offline': 'offline',

	'keep.title': 'Which copy to keep',
	'keep.intro':
		'In every group, Gemello keeps one copy and removes the others. Criteria apply in this order; the cart shows which one decided.',
	'keep.order_reference': 'A copy in a reference folder (and never one in a transit folder)',
	'keep.prefer': 'A copy under these folders, in this order',
	'keep.avoid': 'Not a copy under these folders',
	'keep.copy_names': 'Not a copy named like a copy (“x (1).jpg”, “Copy of x”)',
	'keep.tie': 'Then',
	'keep.tie.oldest': 'the oldest',
	'keep.tie.newest': 'the newest',
	'keep.tie.shortest': 'the shortest path',
	'keep.paths_hint': 'One path per line.',

	'reason.reference': 'in a reference or protected folder',
	'reason.others_in_transit': 'the other copies are in a transit folder',
	'reason.preferred': 'in a preferred folder',
	'reason.others_avoided': 'the other copies are in avoided folders',
	'reason.in_kept_folder': 'inside a folder already kept',
	'reason.not_a_copy_name': 'the others are named like copies',
	'reason.oldest': 'the oldest',
	'reason.newest': 'the newest',
	'reason.shortest': 'the shortest path',
	'reason.first': 'first in alphabetical order',
	'reason.container': 'the folder that contains the other',
	'reason.chosen': 'chosen by you',
	'reason.why': 'Kept: {why}',

	'alert.title': 'Needs attention',
	'alert.sync_one_sided': {
		one: '{path} and {peer} are no longer in sync: {n} file on one side only',
		other: '{path} and {peer} are no longer in sync: {n} files on one side only'
	},
	'alert.sync_diverged': {
		one: '{n} file differs between {path} and {peer}',
		other: '{n} files differ between {path} and {peer}'
	},
	'alert.backup_missing': {
		one: '{n} file of {peer} is missing from its backup {path}',
		other: '{n} files of {peer} are missing from their backup {path}'
	},
	'alert.single_copy': {
		one: '{n} important file has a single copy, in {path}',
		other: '{n} important files have a single copy, in {path}'
	},
	'alert.transit_old': {
		one: '{n} file has been waiting in {path} for over 30 days, with no copy elsewhere',
		other: '{n} files have been waiting in {path} for over 30 days, with no copy elsewhere'
	},
	'alert.archive_only_copy': {
		one: 'The archive {path} holds the only copy of {n} file',
		other: 'The archive {path} holds the only copy of {n} files'
	},
	'alert.this_machine_only': {
		one: '{n} more has copies on this machine only',
		other: '{n} more have copies on this machine only'
	},
	'alert.sides': 'only here: {here} · only there: {there}',
	'alert.last_backup': 'last change in the backup {when}',
	'alert.examples': 'For example:',

	'suggest.title': 'Gemello noticed',
	'suggest.sync': '{path} looks like a folder synced by {tool}',
	'suggest.backup': '{path} looks like a backup',
	'suggest.transit': '{path} looks like a transit folder',
	'suggest.card_import': '{path} looks like a camera card',
	'suggest.twin': 'Same content as {peer}.',
	'suggest.declare': 'Declare “{role}”',
	'suggest.choose_peer': 'Choose the other side',
	'suggest.dismiss': 'Not this time',
	'suggest.more': { one: 'Show {n} more suggestion', other: 'Show {n} more suggestions' },
	'suggest.tool.syncthing': 'Syncthing',
	'suggest.tool.resilio': 'Resilio Sync',
	'suggest.tool.nextcloud': 'Nextcloud or ownCloud',
	'suggest.tool.dropbox': 'Dropbox',
	'suggest.tool.qsync': 'QNAP Qsync',

	'rec.title': 'Recommended',
	'rec.twins': {
		one: '{n} identical folder on {disks}',
		other: '{n} identical folders on {disks}'
	},
	'rec.twins_hint': 'Each folder exists in full elsewhere: one copy is kept, chosen by your rules.',
	'rec.big_files': {
		one: '{n} copied file of 1 GiB or more',
		other: '{n} copied files of 1 GiB or more'
	},
	'rec.big_files_hint': 'Videos, disk images, archives: few files, a lot of space.',
	'rec.copy_names': {
		one: '{n} file named like a copy',
		other: '{n} files named like copies'
	},
	'rec.copy_names_hint': '“x (1).jpg”, “Copy of x”: the original is kept.',
	'rec.transit': {
		one: '{n} file in a transit folder already filed elsewhere',
		other: '{n} files in transit folders already filed elsewhere'
	},
	'rec.transit_hint': 'Downloads and Desktop copies of files you already keep elsewhere.',
	'rec.add': 'Add {size} to the cart',
	'rec.more': {
		one: 'Show {n} more recommendation',
		other: 'Show {n} more recommendations'
	},
	'rec.review': 'Review',
	'rec.added': {
		one: '{n} group added to the cart ({size})',
		other: '{n} groups added to the cart ({size})'
	},
	'rec.none': 'Nothing to recommend for now: everything left needs a look, group by group.',
	'rec.safe': 'Copies inside applications and hidden folders are never removed from here.',

	'home.expected': '{size} of wanted copies (syncs, backups, archives) are not counted.',

	'local.title': 'Settings by place',
	'local.intro':
		'Set them for everything, then adjust them where needed: Global › Machine › Disk › Folder. The closest value wins; ignored patterns add up. Files left out are still indexed, but never counted as duplicates.',
	'local.where': 'Where',
	'local.global': 'Everywhere',
	'local.node': 'Machine',
	'local.volume': 'Disk',
	'local.dir': 'Folder',
	'local.min': 'Smallest file',
	'local.min_hint': 'Empty: inherited.',
	'local.ignore': 'Ignored names',
	'local.ignore_hint':
		'One per line: a name (node_modules) or a pattern (*.tmp). Folders are left out with everything in them.',
	'local.none': 'Nothing set yet: every file counts.',
	'local.edit': 'Edit',
	'local.reset': 'Back to inherited',
	'local.save': 'Save',
	'local.applying': 'Applying: duplicates are being analysed again…',
	'local.saved': 'Saved: duplicates are being analysed again.',
	'local.summary_min': 'files under {size} left out',
	'local.summary_ignore': 'ignored: {names}',
	'local.unit': 'Unit',
	'local.ignored': { one: '{n} file left out ({size})', other: '{n} files left out ({size})' },
	'local.ignored_none': 'no file left out',
	'local.ignored_detail': 'too small: {small} ({small_size}) · by name: {named} ({named_size})',
	'local.ignored_total': 'In all:',
	'local.moved': 'Minimum file size and ignored names are now set in',
	'sources.min': 'minimum size {size}',
	'local.hidden': 'Ignore hidden files and folders',
	'local.hidden_hint':
		'Those whose name starts with a dot, such as .config or .cache, with all they contain: caches and settings of applications.',
	'local.summary_hidden': 'hidden files and folders left out'
};
