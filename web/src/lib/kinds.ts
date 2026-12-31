// What a file is, from its extension: a short label and a colour family for
// the explorer's lists.

export type FileKind = 'video' | 'image' | 'audio' | 'archive' | 'disk' | 'doc' | 'code' | 'other';

const BY_EXT: Record<string, FileKind> = {};
const add = (kind: FileKind, exts: string) => exts.split(' ').forEach((e) => (BY_EXT[e] = kind));
add('video', 'mkv mp4 m4v mov avi wmv webm mpg mpeg ts m2ts mts flv 3gp vob ogv');
add(
	'image',
	'jpg jpeg png gif webp heic heif hif avif tif tiff bmp svg raw nef nrw cr2 cr3 arw srf sr2 dng orf rw2 raf pef srw x3f psd xcf'
);
add('audio', 'mp3 flac wav ogg opus m4a aac wma aiff aif alac ape mid midi');
add('archive', 'zip rar 7z tar gz tgz bz2 xz zst lz4 cab deb rpm apk jar');
add('disk', 'iso img dmg vhd vhdx vmdk qcow2 vdi cue msi exe appimage');
add('doc', 'pdf doc docx odt rtf txt md xls xlsx ods csv ppt pptx odp epub mobi pages numbers key');
add(
	'code',
	'rs ts js mjs py go java c h cpp hpp cs rb php sh json toml yaml yml xml html css svelte sql'
);

export function fileKind(name: string): FileKind {
	const dot = name.lastIndexOf('.');
	if (dot <= 0) return 'other';
	return BY_EXT[name.slice(dot + 1).toLowerCase()] ?? 'other';
}

/** "MKV", "PDF": up to four letters, for the type badge. */
export function extLabel(name: string): string {
	const dot = name.lastIndexOf('.');
	return dot <= 0 ? '' : name.slice(dot + 1, dot + 5).toUpperCase();
}
