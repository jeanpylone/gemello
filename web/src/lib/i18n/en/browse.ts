// Messages for the browse pages.
export default {
	'overview.title': 'Overview',
	'overview.last_analysis': 'Last analysis {when}',
	'overview.unreachable': 'Hub unreachable: {error}',
	'overview.empty_title': 'Nothing indexed yet',
	'overview.empty_body':
		'Choose the folders to analyse: Gemello scans them, then keeps them up to date by itself.',
	'overview.indexed': 'Indexed',
	'overview.indexed_hint': {
		one: '{files} files on {n} volume',
		other: '{files} files on {n} volumes'
	},
	'overview.tile_twins': 'Twin folders',
	'overview.twins_hint': {
		one: '{n} group of folders ≥ 1 MiB',
		other: '{n} groups of folders ≥ 1 MiB'
	},
	'overview.tile_dupes': 'Duplicate files',
	'overview.dupes_hint': {
		one: '{n} group · {pct} of indexed',
		other: '{n} groups · {pct} of indexed'
	},
	'overview.cta_title': 'Ready to reclaim space?',
	'overview.cta_text':
		'Build a plan from twin folders, included folders and duplicate files over 1 MiB. You review every group; nothing moves until you apply it, and it can be undone.',
	'overview.building': 'Building…',
	'overview.clean_up': 'Clean up',
	'overview.included_link': 'Folders included in others →',
	'overview.empty_link': { one: '{n} empty folder →', other: '{n} empty folders →' },
	'overview.volumes': 'Volumes',
	'overview.col_volume': 'Volume',
	'overview.col_status': 'Status',
	'overview.col_files': 'Files',
	'overview.col_size': 'Size',
	'overview.col_identity': 'Identity',
	'overview.removable': 'removable',
	'overview.on_node': 'on {node}',
	'overview.online': 'online',
	'overview.largest_twins': 'Largest twin folders',
	'overview.largest_dupes': 'Largest duplicate files',
	'overview.see_all': 'See all →',
	'overview.no_twins': 'No twin folders.',
	'overview.no_dupes': 'No duplicate files.',

	'tree.title': 'Tree',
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
	'tree.map': 'Open in the duplication map',
	'tree.bar_title': '{share} of the parent folder',
	'tree.more': { one: '{n} more folder', other: '{n} more folders' },
	'tree.own_files': { one: '{n} file directly here', other: '{n} files directly here' },
	'tree.empty': 'Empty folder.',
	'tree.not_analysed': 'Not analysed yet: totals appear after the next analysis.',
	'tree.nothing': 'Nothing indexed yet.',
	'tree.choose_folders': 'Choose folders to analyse →',
	'tree.legend_size': 'share of the parent folder',
	'tree.legend_dup': 'part in duplicate files',
	'map.title': 'Duplication map',
	'map.intro':
		'Area is size, colour is the share of content that also exists elsewhere. Click a folder to zoom in.',
	'map.volume': 'Volume',
	'map.not_found': 'Folder not found — run `gemello analyze`.',
	'map.path': 'Path',
	'map.dup_stats': '{size} in duplicated files ({pct})',
	'map.tile_label': '{name}, {size}, {pct} duplicated',
	'map.no_files': 'This folder holds no files.',
	'map.legend_max': '{pct} duplicated',
	'map.tip_dup': '{size} duplicated ({pct})',

	'twins.title': 'Twin folders',
	'twins.intro':
		'Folders holding the same files. <em>Identical</em> copies also share names and layout; <em>same content</em> means the files were renamed or reorganised (letters mark each layout). <em>Included</em> folders are entirely contained in a bigger one.',
	'twins.tab_twins': 'Twins',
	'twins.tab_included': 'Included',
	'twins.note':
		'Groups can overlap (a folder and its sub-folder may appear in different groups): plans compute the exact savings.',
	'twins.included_note':
		'A scattered folder can contain sub-folders that are fully contained elsewhere: both are listed.',

	'dupes.title': 'Duplicate files',
	'dupes.intro': 'Files with identical content (BLAKE3), wherever they are. Hard links count once.',

	'groups.count_folders': {
		one: '<strong>{n}</strong> group of folders',
		other: '<strong>{n}</strong> groups of folders'
	},
	'groups.count_included': {
		one: '<strong>{n}</strong> group of included folders',
		other: '<strong>{n}</strong> groups of included folders'
	},
	'groups.count_files': {
		one: '<strong>{n}</strong> group of files',
		other: '<strong>{n}</strong> groups of files'
	},
	'groups.reclaimable': '<strong>{size}</strong> reclaimable',
	'groups.size': 'Size',
	'groups.any_size': 'any size',
	'groups.at_least': '≥ {size}',
	'groups.nothing': 'Nothing found.',
	'groups.hidden': {
		one: '{n} smaller group is hidden by the size filter.',
		other: '{n} smaller groups are hidden by the size filter.'
	},
	'groups.show_all': 'Show all sizes',
	'groups.show_more': { one: 'Show {n} more', other: 'Show {n} more' },

	'card.reclaimable': '{size} reclaimable',
	'card.identical': 'Identical copies',
	'card.same_content': {
		one: 'Same content · {n} layout',
		other: 'Same content · {n} layouts'
	},
	'card.remote': 'remote',
	'card.offline': 'offline',
	'card.compare': 'Compare side by side →',
	'card.copies': { one: '{n} copy', other: '{n} copies' },
	'card.hardlink': 'hard link',
	'card.hardlink_title': 'Shares its data with another copy',
	'card.contained': 'Contained in another folder',
	'card.scattered': 'Copied elsewhere, scattered',
	'card.folder': 'folder',
	'card.inside': '⊂ inside',
	'card.share_of_it': '{pct} of it',
	'card.scattered_note':
		'Every file of this folder already exists somewhere else, but not gathered in a single folder.'
};
