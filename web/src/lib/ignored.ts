// Files left out by the settings, as counted by the last analysis.
import type { IgnoredCount, LocalsView, Scope } from '#lib/api.ts';

const ZERO: IgnoredCount = { small_files: 0, small_bytes: 0, named_files: 0, named_bytes: 0 };

function sum(counts: (IgnoredCount | undefined)[]): IgnoredCount {
	const s = { ...ZERO };
	for (const c of counts) {
		if (!c) continue;
		s.small_files += c.small_files;
		s.small_bytes += c.small_bytes;
		s.named_files += c.named_files;
		s.named_bytes += c.named_bytes;
	}
	return s;
}

/** Everything left out in a scope (a machine: all its disks). */
export function ignoredIn(view: LocalsView, scope: Scope): IgnoredCount {
	const vols = view.ignored.volumes;
	switch (scope.kind) {
		case 'global':
			return sum(Object.values(vols));
		case 'node':
			return sum(view.volume_nodes.filter(([, n]) => n === scope.id).map(([v]) => vols[v]));
		case 'volume':
			return sum([vols[scope.id]]);
		case 'dir':
			return sum([view.ignored.dirs[scope.id]]);
	}
}

export const files = (c: IgnoredCount) => c.small_files + c.named_files;
export const size = (c: IgnoredCount) => c.small_bytes + c.named_bytes;

/** The minimum size in effect at the root of a disk (closest scope wins). */
export function minSizeOf(view: LocalsView, volume: number): number {
	const node = view.volume_nodes.find(([v]) => v === volume)?.[1];
	const of = (s: Scope) =>
		view.scopes.find(
			(x) =>
				x.scope.kind === s.kind && (s.kind === 'global' || ('id' in x.scope && x.scope.id === s.id))
		)?.local.min_file_size;
	return (
		of({ kind: 'volume', id: volume }) ??
		(node === undefined ? undefined : of({ kind: 'node', id: node })) ??
		of({ kind: 'global' }) ??
		0
	);
}
