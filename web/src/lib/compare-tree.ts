// Two folders as one tree, side by side (as in Meld): every path of either
// side, with what each side has there.
import type { CompareRow, CompareStatus } from '#lib/api.ts';

/** A side of a row: the file's entry (previews), size and date. */
export type Side = { size: number; mtime?: number; id?: number };

export type CNode = {
	name: string;
	path: string;
	dir: boolean;
	depth: number;
	children: CNode[];
	left: Side | null;
	right: Side | null;
	/** Files: how the two sides relate. Moved files appear twice. */
	status: CompareStatus | null;
	/** Moved files: where the other side has it, and that side. */
	other: string | null;
	otherSide: Side | null;
	/** Differences below (files: 0 or 1). */
	diffs: number;
	files: number;
};

const isDiff = (s: CompareStatus) => s !== 'same';

function node(name: string, path: string, dir: boolean, depth: number): CNode {
	return {
		name,
		path,
		dir,
		depth,
		children: [],
		left: null,
		right: null,
		status: null,
		other: null,
		otherSide: null,
		diffs: 0,
		files: 0
	};
}

export function buildTree(rows: CompareRow[]): CNode {
	const root = node('', '', true, -1);
	const dirs = new Map<string, CNode>([['', root]]);
	const dirOf = (path: string): CNode => {
		const found = dirs.get(path);
		if (found) return found;
		const cut = path.lastIndexOf('/');
		const parent = dirOf(cut < 0 ? '' : path.slice(0, cut));
		const d = node(path.slice(cut + 1), path, true, parent.depth + 1);
		parent.children.push(d);
		dirs.set(path, d);
		return d;
	};
	const put = (
		path: string,
		status: CompareStatus,
		left: Side | null,
		right: Side | null,
		other: string | null,
		otherSide: Side | null = null
	) => {
		const cut = path.lastIndexOf('/');
		const parent = dirOf(cut < 0 ? '' : path.slice(0, cut));
		const f = node(path.slice(cut + 1), path, false, parent.depth + 1);
		Object.assign(f, {
			status,
			left,
			right,
			other,
			otherSide,
			files: 1,
			diffs: isDiff(status) ? 1 : 0
		});
		parent.children.push(f);
	};
	for (const r of rows) {
		const sa: Side = { size: r.size, mtime: r.mtime_a, id: r.a_id };
		const sb: Side = { size: r.size_b ?? r.size, mtime: r.mtime_b, id: r.b_id };
		if (r.status === 'moved' && r.a && r.b) {
			put(r.a, 'moved', sa, null, r.b, sb);
			put(r.b, 'moved', null, sb, r.a, sa);
		} else if (r.status === 'only_b' && r.b) {
			put(r.b, 'only_b', null, { size: r.size, mtime: r.mtime_b, id: r.b_id }, null);
		} else if (r.a) {
			put(r.a, r.status, sa, r.status === 'only_a' ? null : sb, null);
		}
	}
	// Folders: present on a side when something below is; totals.
	const finish = (d: CNode) => {
		let size = [0, 0];
		for (const c of d.children) {
			if (c.dir) finish(c);
			d.diffs += c.diffs;
			d.files += c.files;
			if (c.left) size[0] += c.left.size;
			if (c.right) size[1] += c.right.size;
			d.left ??= c.left ? { size: 0 } : null;
			d.right ??= c.right ? { size: 0 } : null;
		}
		if (d.left) d.left.size = size[0];
		if (d.right) d.right.size = size[1];
		d.children.sort((x, y) => (x.dir !== y.dir ? (x.dir ? -1 : 1) : x.name.localeCompare(y.name)));
		size = [0, 0];
	};
	finish(root);
	return root;
}

/** Visible rows: open folders only; with `diffOnly`, what differs only. */
export function flatten(root: CNode, open: Set<string>, diffOnly: boolean, max: number): CNode[] {
	const out: CNode[] = [];
	const walk = (d: CNode) => {
		for (const c of d.children) {
			if (out.length >= max) return;
			if (diffOnly && c.diffs === 0) continue;
			out.push(c);
			if (c.dir && open.has(c.path)) walk(c);
		}
	};
	walk(root);
	return out;
}

/** Folders opened at first: those with differences, a few levels deep. */
export function initiallyOpen(root: CNode, depth = 3): Set<string> {
	const open = new Set<string>();
	const walk = (d: CNode) => {
		for (const c of d.children) {
			if (c.dir && c.diffs > 0 && c.depth < depth) {
				open.add(c.path);
				walk(c);
			}
		}
	};
	walk(root);
	return open;
}

export function allDirs(root: CNode): string[] {
	const out: string[] = [];
	const walk = (d: CNode) => {
		for (const c of d.children)
			if (c.dir) {
				out.push(c.path);
				walk(c);
			}
	};
	walk(root);
	return out;
}
