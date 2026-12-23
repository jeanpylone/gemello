// Similar photos page.
export default {
	'similar.title': 'Similar photos',
	'similar.intro':
		'The same picture resized, recompressed, rotated or lightly edited: Gemello compares what the photos look like, not their bytes. Exact copies are listed under duplicate files.',
	'similar.analyse': 'Analyse photos',
	'similar.analyse_new': 'Analyse new photos',
	'similar.running': 'Analysing photos… {done} / {total}',
	'similar.stats': {
		one: '<strong>{n}</strong> photo analysed',
		other: '<strong>{n}</strong> photos analysed'
	},
	'similar.undecodable': { one: '{n} unreadable', other: '{n} unreadable' },
	'similar.tolerance': 'Tolerance',
	'similar.strict': 'Strict',
	'similar.loose': 'Loose',
	'similar.groups': {
		one: '<strong>{n}</strong> group of similar photos',
		other: '<strong>{n}</strong> groups of similar photos'
	},
	'similar.reclaimable': '{size} to reclaim by keeping only the best version of each',
	'similar.best': 'Best quality',
	'similar.best_title': 'Highest resolution, then largest file',
	'similar.difference': 'Δ {n}',
	'similar.difference_title': 'Visual difference with the best version (0 = looks identical)',
	'similar.copies': { one: '+{n} exact copy', other: '+{n} exact copies' },
	'similar.open': 'Open the full picture',
	'similar.none': 'No similar photos found at this tolerance.',
	'similar.never':
		'Photos have not been analysed yet. The analysis reads every picture once (JPEG, PNG, WebP, GIF, BMP, TIFF); later runs only look at new or modified ones.',
	'similar.remote_note': 'Photos on other nodes are not analysed yet.'
};
