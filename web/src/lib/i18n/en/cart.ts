// The cart and its history.
export default {
	'cart.title': 'Cart',
	'cart.intro':
		'Everything you decided to remove, from any page. Nothing moves until you execute the cart; then everything can be put back from the history.',
	'cart.add': 'Add to cart',
	'cart.in_cart': 'In the cart',
	'cart.added': 'Added to the cart: {size} to free',
	'cart.not_added': 'Not added: {reason}',
	'cart.empty': 'The cart is empty',
	'cart.empty_hint':
		'Add identical folders or duplicate files from their pages with “Add to cart”. You review everything here before anything moves.',
	'cart.groups': { one: '{n} group', other: '{n} groups' },
	'cart.removals': { one: '{n} copy to remove', other: '{n} copies to remove' },
	'cart.mode':
		'Copies go to a quarantine folder on their own disk, kept {days} days: until then, everything can be put back.',
	'cart.mode_forever':
		'Copies go to a quarantine folder on their own disk, kept until you purge it: until then, everything can be put back.',
	'cart.actions_off':
		'Actions are disabled on this hub: start it with --allow-actions (the service does).',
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
	'cart.history': 'History',
	'cart.no_history': 'Nothing executed yet.',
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
	'purge.protected': 'This file is protected: its copies cannot all be deleted.'
};
