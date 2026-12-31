/** Big files, as a list: tick, then delete every copy or keep. */
export default {
	'triage.big': 'Big files',
	'big.intro':
		'The files that take the most room, duplicated or not, biggest first. Tick those you no longer need: nothing is ticked for you.',
	'big.keep': 'Keep',
	'big.kept': {
		one: 'Kept: tagged Keep, it will not be shown again.',
		other: '{n} kept: tagged Keep, they will not be shown again.'
	},
	'big.kind.all': 'Any kind',
	'big.kind.video': 'Videos',
	'big.kind.archive': 'Archives',
	'big.kind.image': 'Disk images',
	'big.kind.audio': 'Sound',
	'big.kind.other': 'Others',
	'big.kind1.video': 'Video',
	'big.kind1.archive': 'Archive',
	'big.kind1.image': 'Disk image',
	'big.kind1.audio': 'Sound',
	'big.kind1.other': 'File',
	'big.any_age': 'Any date',
	'big.older': {
		one: 'Untouched for {n} year',
		other: 'Untouched for {n} years'
	},
	'big.f.size': 'Size',
	'big.f.kind': 'Kind',
	'big.f.age': 'Date',
	'big.f.sort': 'Order',
	'big.sort.size': 'Biggest first',
	'big.sort.oldest': 'Oldest first',
	'big.summary': {
		one: '{n} file · {size}',
		other: '{n} files · {size} in all'
	},
	'big.hidden_system': {
		one: '{n} file inside an application is hidden (deleting it may break it)',
		other: '{n} files inside applications are hidden (deleting them may break them)'
	},
	'big.show': 'Show',
	'big.empty': 'No big file matches these filters.',
	'big.select_all': 'Tick every file shown',
	'big.col.file': 'File',
	'big.col.copies': 'Copies',
	'big.col.size': 'Space taken',
	'big.col.modified': 'Modified',
	'big.copies': { one: '{n} copy', other: '{n} copies' },
	'big.years': { one: '{n} year ago', other: '{n} years ago' },
	'big.app_warning': 'inside an application: deleting it may break it',
	'big.in_cart': 'In the cart',
	'big.take_out': 'take out',
	'big.offline': 'disk not connected',
	'big.more': { one: 'Show {n} more', other: 'Show {n} more' },
	'big.key_tick': 'tick',
	'big.key_open': 'copies and preview',
	'big.selected': {
		one: '{n} file ticked · {size}',
		other: '{n} files ticked · {size}'
	},
	'big.delete': 'Delete every copy…',
	'big.clear': 'Untick all',
	'big.added': {
		one: '{n} file in the cart ({size} to free).',
		other: '{n} files in the cart ({size} to free).'
	},
	'big.refused': {
		one: '{n} file could not be added (protected, out of reach or already in the cart).',
		other: '{n} files could not be added (protected, out of reach or already in the cart).'
	},
	'big.folders': 'Big folders',
	'big.kind1.folder': 'Folder',
	'big.dirs_intro':
		'Folders that take a lot of room with many small files (a game, a project, years of photos). Big files have their own list. Nothing is ticked for you.',
	'big.dirs_summary': { one: '{n} folder · {size}', other: '{n} folders · {size} in all' },
	'big.dirs_hidden': {
		one: '{n} folder of an application is hidden (deleting it may break it)',
		other: '{n} folders of applications are hidden (deleting them may break them)'
	},
	'big.dirs_empty': 'No big folder matches these filters.',
	'big.dirs_loading': 'Looking for the big folders… (a few seconds the first time)',
	'big.dirs_selected': { one: '{n} folder ticked · {size}', other: '{n} folders ticked · {size}' },
	'big.dirs_added': {
		one: '{n} folder in the cart ({size} to free).',
		other: '{n} folders in the cart ({size} to free).'
	},
	'big.dirs_refused': {
		one: '{n} folder could not be added (protected, out of reach or already in the cart).',
		other: '{n} folders could not be added (protected, out of reach or already in the cart).'
	},
	'big.dirs_delete': 'Delete the folder…',
	'big.elsewhere': '{pc} also exists elsewhere',
	'big.open': 'Open in Files'
};
