// Messages for the browse pages.
export default {
	'overview.unreachable': 'Hub unreachable: {error}',
	'overview.empty_title': 'Nothing indexed yet',
	'overview.empty_body':
		'Choose the folders to analyse: Gemello scans them, then keeps them up to date by itself.',

	'tree.intro':
		'Every disk of every machine in one tree, with the space taken by duplicate files at each level.',
	'tree.order': 'Sort by',
	'tree.order.size': 'Size',
	'tree.order.duplicated': 'Duplicates',
	'tree.order.name': 'Name',
	'tree.col.name': 'Name',
	'tree.col.size': 'Size',
	'tree.col.files': 'Files',
	'tree.col.dup': 'In duplicates',
	'tree.this_machine': '{name} (this machine)',
	'tree.open': 'Open',
	'tree.close': 'Close',
	'tree.twin': 'twin',
	'tree.twin_title': 'Another folder holds the very same files: compare them',
	'tree.all_dup': 'all duplicated',
	'tree.all_dup_title': 'Every file of this folder also exists somewhere else',
	'tree.more': { one: '{n} more folder', other: '{n} more folders' },
	'tree.own_files': { one: '{n} file directly here', other: '{n} files directly here' },
	'tree.empty': 'Empty folder.',
	'tree.not_analysed': 'Not analysed yet: totals appear after the next analysis.',
	'tree.nothing': 'Nothing indexed yet.',
	'tree.choose_folders': 'Choose folders to analyse →',
	'tree.legend_size': 'share of the parent folder',
	'tree.legend_dup': 'part in duplicate files',

	'groups.size': 'Size',

	'card.offline': 'offline'
};
