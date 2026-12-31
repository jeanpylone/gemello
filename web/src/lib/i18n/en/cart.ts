// The cart and its history.
export default {
	'cart.title': 'Cart',
	'cart.added': 'Added to the cart: {size} to free',
	'cart.not_added': 'Not added: {reason}',
	'cart.empty': 'The cart is empty',
	'cart.groups': { one: '{n} group', other: '{n} groups' },
	'cart.removals': { one: '{n} copy to remove', other: '{n} copies to remove' },
	'cart.mode':
		'Copies go to a quarantine folder on their own disk, kept {days} days: until then, everything can be put back.',
	'cart.mode_forever':
		'Copies go to a quarantine folder on their own disk, kept until you purge it: until then, everything can be put back.',
	'cart.actions_off':
		'Actions are off on this hub: turn on “Allow changing files” on the System page.',
	'cart.execute': 'Move {size} to quarantine',
	'cart.confirm': {
		one: 'Move {n} copy ({size}) to quarantine, on {disks} disk(s)? Each one is compared byte by byte with the kept copy just before.',
		other:
			'Move {n} copies ({size}) to quarantine, on {disks} disk(s)? Each one is compared byte by byte with the kept copy just before.'
	},
	'cart.confirm_go': 'Yes, move them',
	'cart.clear': 'Empty the cart',
	'cart.checks': 'Checks',
	'cart.check_keep': 'Every group keeps a copy, never inside a removed folder',
	'cart.check_bytes': 'Each copy is compared byte by byte with the kept one just before moving',
	'cart.check_offline': {
		one: '{n} copy is on a disk that is not reachable now: it will be skipped',
		other: '{n} copies are on disks that are not reachable now: they will be skipped'
	},
	'cart.check_removable': {
		one: '{n} kept copy is on a removable disk: it may become the only copy',
		other: '{n} kept copies are on removable disks: they may become the only copies'
	},
	'cart.by_disk': 'Freed on each disk',
	'cart.contents': 'Contents',
	'cart.kind.twin': 'Identical folders',
	'cart.kind.included': 'Folder inside another',
	'cart.kind.dupe': 'Identical files',
	'cart.kept': 'Kept',
	'cart.removed': 'Removed',
	'cart.keep_this': 'Keep this one',
	'cart.remove': 'Take out of the cart',
	'cart.more': { one: 'Show {n} more group', other: 'Show {n} more groups' },
	'cart.purged_on': 'quarantine emptied on {date}',
	'cart.undo': 'Put back',
	'cart.purge': 'Empty quarantine now',
	'cart.undo_q': 'Put every copy back where it was?',
	'cart.purge_q': 'Delete the quarantined copies for good?',
	'cart.yes': 'Yes',
	'cart.keep_for': 'Keep quarantines for',
	'cart.days_hint': 'days (0: until emptied by hand)',
	'cart.saved': 'Saved',
	'cart.details': 'Details',
	'cart.job.execute': 'Moving to quarantine',
	'cart.job.undo': 'Putting back',
	'cart.job.purge': 'Emptying the quarantine',
	'cart.job.result': 'Done: {done} moved, {skipped} skipped, {failed} failed.',
	'cart.kind.purge': 'Every copy deleted',
	'cart.check_purges': {
		one: '{n} file loses every copy: none is kept',
		other: '{n} files lose every copy: none is kept'
	},
	'cart.no_copy_kept': 'No copy is kept: every copy goes to the quarantine.',
	'purge.button': 'Delete every copy',
	'purge.key': 'Del',
	'purge.title': 'Delete every copy of {name}?',
	'purge.intro': {
		one: 'The only copy goes ({size}):',
		other: 'All {n} copies go, {size} in all:'
	},
	'purge.safety':
		'They go to the quarantine when the cart is run, and can be put back until it is emptied. Copies in protected folders stay.',
	'purge.sure': 'I understand that no copy of this file will be left.',
	'purge.sure_n': 'I understand that no copy of these files will be left.',
	'purge.title_n': {
		one: 'Delete every copy of {n} file?',
		other: 'Delete every copy of {n} files?'
	},
	'purge.confirm': { one: 'Delete the copy', other: 'Delete the {n} copies' },
	'purge.cancel': 'Cancel',
	'purge.added': {
		one: '{n} copy in the cart ({size} to free).',
		other: '{n} copies in the cart ({size} to free).'
	},
	'purge.some_stay': {
		one: '{n} copy stays (protected, out of reach or already in the cart).',
		other: '{n} copies stay (protected, out of reach or already in the cart).'
	},
	'purge.protected': 'This file is protected: its copies cannot all be deleted.',
	'purge.dirs_title': 'Delete the folder {name}?',
	'purge.dirs_title_n': { one: 'Delete {n} folder?', other: 'Delete {n} folders?' },
	'purge.dirs_intro': {
		one: 'The folder goes with all it holds ({size}):',
		other: 'The {n} folders go with all they hold, {size} in all:'
	},
	'purge.dirs_safety':
		'They go to the quarantine when the cart is run, and can be put back until it is emptied. A folder that changed since the last analysis is left alone.',
	'purge.dirs_sure': 'I understand that files that exist nowhere else will be lost.',
	'purge.dirs_confirm': { one: 'Delete the folder', other: 'Delete the {n} folders' },
	'cart.kind.folder': 'Folder deleted',
	'cart.folder_gone':
		'The whole folder goes to the quarantine, even files that exist nowhere else.',
	'cart.check_folders': {
		one: '{n} whole folder goes, even files that exist nowhere else',
		other: '{n} whole folders go, even files that exist nowhere else'
	},
	'cart.then': 'What becomes of the copies',
	'cart.then.quarantine': 'Removed',
	'cart.then.reflink': 'Clones',
	'cart.then.hardlink': 'Hard links',
	'cart.then.symlink': 'Symbolic links',
	'cart.hint.reflink':
		'Each copy stays where it is but takes no room of its own. Changing one leaves the other as it is.',
	'cart.hint.hardlink':
		'Each copy stays where it is and is one and the same file as the kept one: changing one changes the other.',
	'cart.hint.symlink':
		'Each copy becomes a shortcut to the kept one. If that one is moved or deleted, the shortcut leads nowhere.',
	'cart.links_undo': 'The space is freed at once, and it can be undone.',
	'cart.check_unlinked': {
		one: '{n} item cannot become a link: it will be removed',
		other: '{n} items cannot become links: they will be removed'
	},
	'cart.becomes': 'Becomes a link',
	'cart.execute_links': 'Free {size}',
	'cart.confirm_links':
		'Become links: {links}. Removed: {removed}. Space freed: {size}. Each copy is compared byte by byte with the kept one just before.',
	'cart.job.links': 'Replacing by links',
	'cart.job.result_links': 'Done: {done} handled, {skipped} skipped, {failed} failed.',
	'plans.action.reflink': 'Clones',
	'plans.action.symlink': 'Symbolic links',
	'plan.op.reflink': 'clone',
	'plan.op.symlink': 'symbolic link'
};
