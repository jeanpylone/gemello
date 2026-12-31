// The clean-up page: what is worth a look.
export default {
	'nav.cleanup': 'Clean-up',
	'cleanup.title': 'Clean-up',
	'cleanup.intro':
		'What Gemello found worth a look on all your disks. Nothing is deleted without going through the cart.',
	'cleanup.nothing': 'Nothing to do',
	'cleanup.dup': 'Duplicate files',
	'cleanup.dup_text': 'Files in several copies, wanted copies (sync, backup folders) left out.',
	'cleanup.dup_go': 'Sort the duplicates',
	'cleanup.dup_value': '{size} to free',
	'cleanup.unique': 'No backup',
	'cleanup.unique_text':
		'Photos and videos that exist in one copy only, on one disk. Copy them somewhere else first.',
	'cleanup.unique_go': 'See them',
	'cleanup.unique_value': { one: '{n} file · {size}', other: '{n} files · {size}' },
	'cleanup.folders': 'Twin folders',
	'cleanup.folders_text': 'Whole folders with the same contents somewhere else.',
	'cleanup.folders_go': 'Compare them',
	'cleanup.folders_value': { one: '{n} folder', other: '{n} folders' },
	'cleanup.big': 'Large files',
	'cleanup.big_text': 'Files over 1 GiB: videos, disk images, archives you may no longer need.',
	'cleanup.big_go': 'See the list',
	'cleanup.big_value': { one: '{n} file · {size}', other: '{n} files · {size}' },
	'cleanup.photos': 'Similar photos',
	'cleanup.photos_text': 'Bursts and edits that are nearly the same: keep the best of each series.',
	'cleanup.photos_go': 'Compare them',
	'cleanup.photos_value': '{n} photos compared',
	'cleanup.photos_none': 'Not compared yet',
	'cleanup.empty': 'Empty folders',
	'cleanup.empty_text': 'Left behind by old installs and syncs.',
	'cleanup.empty_go': 'See the list',
	'cleanup.empty_value': { one: '{n} folder', other: '{n} folders' },
	'cleanup.back': 'Back after deletion',
	'cleanup.back_text': 'Contents deleted through Gemello that came back (a sync, a restore).',
	'cleanup.back_go': 'See them',
	'cleanup.back_value': { one: '{n} file · {size}', other: '{n} files · {size}' },
	'cleanup.damaged': 'Damaged files',
	'cleanup.damaged_text':
		'Every file gets a fingerprint and is read again from time to time: a file whose contents changed by themselves is damaged.',
	'cleanup.damaged_go': 'See them',
	'cleanup.damaged_value': { one: '{n} damaged file', other: '{n} damaged files' },
	'cleanup.damaged_progress': '{pc} of the files fingerprinted',
	'triage.near': 'Nearly the same',
	'cleanup.near': 'Nearly the same folders',
	'cleanup.near_text': 'Two versions of one folder: most files in common, a few on one side only.',
	'cleanup.near_go': 'Compare them',
	'cleanup.near_value': { one: '{n} pair', other: '{n} pairs' },
	'near.intro':
		'Folders with most of their files in common. Copy what is missing from one into the other: then the first can go, and nothing is lost.',
	'near.alike': '{pc} in common',
	'near.inside': '{pc} of the first is in the second',
	'near.only': { one: '{n} file only here ({size})', other: '{n} files only here ({size})' },
	'near.all_there': 'Everything here is also in the other',
	'near.compare': 'See the differences',
	'near.remove': 'Remove this one',
	'near.complete': 'Add these to the other',
	'near.complete_hint':
		'Copies the files found only here into the other folder. Nothing there is replaced, and it can be undone.',
	'near.none': 'No nearly identical folders.',
	'ops.kind.merge': 'Complete a folder',
	'triage.versions': 'Other versions',
	'cleanup.versions': 'The same in another version',
	'cleanup.versions_text':
		'One film in two qualities, one song in two formats, two drafts of a document.',
	'cleanup.versions_go': 'Compare them',
	'cleanup.versions_value': {
		one: '{n} file in several versions',
		other: '{n} files in several versions'
	},
	'alike.sounds': 'Sounds',
	'alike.documents': 'Documents',
	'alike.video':
		'The same video, by its pictures: another quality, size or format. The best comes first.',
	'alike.audio':
		'The same recording, by ear and not by its name: another quality or format. The best comes first.',
	'alike.document':
		'Texts with most of their words in common: drafts, exports. The latest comes first.',
	'alike.total': {
		one: '{n} in several versions · {size} to free',
		other: '{n} in several versions · {size} to free'
	},
	'alike.left': {
		one: '{n} file still to look at, in the background',
		other: '{n} files still to look at, in the background'
	},
	'alike.needs': 'To compare these files, install {tool} on the computer that holds them.',
	'alike.none': 'None found so far.',
	'alike.look': 'Look'
};
