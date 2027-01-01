// Typed client for the hub API (crates/gemello-hub).

export type Volume = {
	id: number;
	fs_uuid: string;
	label: string | null;
	fs_type: string | null;
	total_bytes: number | null;
	mount_hint: string | null;
	removable: boolean;
	last_seen: number | null;
	files: number;
	bytes: number;
	/** Bytes in files that have a copy elsewhere. */
	dup_bytes: number;
	online: boolean;
	root_entry: number | null;
	node: string;
	remote: boolean;
};

export type SimilarPhoto = {
	entry_id: number;
	path: string;
	volume: string;
	online: boolean;
	/** On another machine (its agent acts on it). */
	remote: boolean;
	size: number;
	mtime: number;
	width: number;
	height: number;
	distance: number;
	copies: number;
	best: boolean;
};

export type SimilarView = {
	fingerprinted: number;
	undecodable: number;
	distance: number;
	groups: { photos: SimilarPhoto[]; reclaimable: number }[];
	/** [done, total] while pictures are being fingerprinted. */
	running: [number, number] | null;
};

export type Summary = {
	files: number;
	bytes: number;
	dup_groups: number;
	dup_reclaimable: number;
	last_analysis: number | null;
	volumes: Volume[];
};

export type FileKind = 'photos' | 'videos' | 'music' | 'documents' | 'archives' | 'other';

export type Slice<K> = { key: K; groups: number; reclaimable: number };

/** What keeping one copy of each duplicate file would free. */
export type Reclaim = {
	groups: number;
	/** Hard links count once. */
	reclaimable: number;
	/** Every copy of those files, the kept one included. */
	duplicated: number;
	/** Wanted copies (sync, backup, archive folders), left out of reclaimable. */
	expected: number;
	by_kind: Slice<FileKind>[];
	/** Size classes: at least `key` bytes, largest first (the last is 0). */
	by_size: Slice<number>[];
};

export type Overview = Summary & { reclaim: Reclaim };

export type TreeNode = {
	entry_id: number | null;
	name: string;
	bytes: number;
	dup_bytes: number;
	files: number;
	children: TreeNode[];
};

export type DirOrder = 'size' | 'duplicated' | 'name';

/** A sub-folder in the global tree. */
export type DirRow = {
	entry_id: number;
	name: string;
	bytes: number;
	files: number;
	dup_bytes: number;
	has_subdirs: boolean;
	/** A folder elsewhere with the very same files. */
	twin: number | null;
};

export type DirChildren = {
	entry_id: number;
	volume_id: number;
	path: string;
	online: boolean;
	dirs: DirRow[];
	more: number;
	more_bytes: number;
	own_files: number;
	own_bytes: number;
	own_dup_bytes: number;
};

export type TreeView = {
	volume_id: number;
	path: string;
	online: boolean;
	crumbs: { entry_id: number; name: string }[];
	root: TreeNode;
};

export type TwinDir = {
	entry_id: number;
	volume_id: number;
	volume: string;
	path: string;
	online: boolean;
	remote: boolean;
	variant: number;
};

export type TwinGroup = {
	kind: 'identical' | 'same-content';
	bytes: number;
	files: number;
	reclaimable: number;
	dirs: TwinDir[];
};

export type DupFile = {
	entry_id: number;
	volume_id: number;
	volume: string;
	path: string;
	online: boolean;
	remote: boolean;
	hardlink: boolean;
};

export type DupGroup = {
	hash: string;
	size: number;
	reclaimable: number;
	files: DupFile[];
};

export type Inclusion = {
	kind: 'contained' | 'scattered';
	dir: TwinDir;
	bytes: number;
	files: number;
	container: TwinDir | null;
	container_bytes: number;
	container_files: number;
	reclaimable: number;
};

/** Folders with most of their files in common. */
export type Near = {
	/** Two versions of one folder, or `a` mostly inside `b`. */
	kind: 'alike' | 'inside';
	a: TwinDir;
	b: TwinDir;
	a_files: number;
	a_bytes: number;
	b_files: number;
	b_bytes: number;
	common_files: number;
	common_bytes: number;
	only_a: number;
	only_a_bytes: number;
	only_b: number;
	only_b_bytes: number;
	key: string;
};

/** What changed since a week ago. */
export type Week = {
	/** Days since 1970. */
	since: number;
	files: number;
	bytes: number;
	dup_bytes: number;
	freed: number;
};

/** A place without Gemello. */
export type Source = {
	kind: 'sftp' | 'webdav' | 's3';
	name: string;
	address: string;
	/** S3: the access key and its secret. */
	user: string;
	password: string;
	region: string;
	/** SHA-256 of a certificate nobody vouches for, accepted by the user. */
	certificate?: string;
};

/** A server whose certificate has to be accepted. */
export class UnknownCertificate extends Error {
	constructor(public certificate: string) {
		super(certificate);
	}
}

/** Videos, sounds or documents in several versions. */
export type AlikeKind = 'video' | 'audio' | 'document';
export type AlikeGroup = {
	kind: AlikeKind;
	/** The best first (documents: the latest). */
	versions: {
		/** Its copies: they go together. */
		entries: number[];
		path: string;
		online: boolean;
		size: number;
		/** Nanoseconds. */
		mtime: number;
		format: string;
		seconds: number | null;
		width: number | null;
		height: number | null;
	}[];
	bytes: number;
	key: string;
};
export type AlikeList = {
	groups: AlikeGroup[];
	total: number;
	bytes: number;
	/** Groups of videos, sounds, documents. */
	counts: [number, number, number];
	progress: { done: number; left: number };
	/** A tool to install to compare them. */
	needs: string | null;
};

export type CompareStatus = 'same' | 'moved' | 'changed' | 'unverified' | 'only_a' | 'only_b';
export type CompareRow = {
	status: CompareStatus;
	a: string | null;
	b: string | null;
	/** Entries of the files, for previews. */
	a_id?: number;
	b_id?: number;
	size: number;
	size_b?: number;
	mtime_a?: number;
	mtime_b?: number;
};

export type CompareSide = {
	entry_id: number;
	path: string;
	/** Reachable from this machine, or on an agent. */
	online: boolean;
	remote: boolean;
	files: number;
	bytes: number;
};

/** Where the copies of a folder's files are. */
export type Elsewhere = {
	dir: CompareSide;
	dup_files: number;
	dup_bytes: number;
	/** Size with a copy inside the folder itself. */
	inside_bytes: number;
	places: {
		entry_id: number;
		path: string;
		online: boolean;
		remote: boolean;
		/** Files of the folder found there, and their size. */
		files: number;
		bytes: number;
		total_bytes: number;
		total_files: number;
	}[];
	more: number;
};

export type Comparison = {
	a: CompareSide;
	b: CompareSide;
	counts: {
		same: number;
		moved: number;
		changed: number;
		only_a: number;
		only_b: number;
		unverified: number;
		a_bytes_in_b: number;
	};
	rows: CompareRow[];
	truncated: boolean;
};

export type SearchHit = {
	entry_id: number;
	is_dir: boolean;
	name: string;
	path: string;
	size: number;
	online: boolean;
	remote: boolean;
	copies: number;
	/** Offline: when its disk was last seen (seconds). */
	seen?: number;
};

export type EmptyDirs = {
	total: number;
	items: { entry_id: number; path: string; online: boolean }[];
};

export type Page<T> = { total: number; reclaimable: number; items: T[] };

export type DaemonEvent = {
	at: number;
	level: 'info' | 'warn' | 'error';
	message: string;
};

export type SystemStatus =
	| { supervised: false; version: string }
	| {
			supervised: true;
			daemon_version: string;
			target: string;
			pid: number;
			started_at: number;
			updated_at: number;
			state:
				'starting' | 'running' | 'probation' | 'restarting' | 'degraded' | 'updating' | 'stopping';
			policy: 'notify' | 'auto' | 'off';
			sources: string[];
			current: string | null;
			previous: string | null;
			installed: string[];
			bad: string[];
			worker: {
				version: string;
				pid: number;
				started_at: number;
				healthy: boolean;
				last_health_ok: number | null;
				consecutive_failures: number;
				rss_bytes: number | null;
				busy: boolean;
			} | null;
			restarts: number;
			last_exit: string | null;
			available: {
				version: string;
				released: number;
				source: string;
				schema_change: boolean;
			} | null;
			last_check: number | null;
			check_problems: string[];
			last_update: {
				from: string | null;
				to: string;
				at: number;
				ok: boolean;
				message: string;
			} | null;
			disk_free_bytes: number | null;
			index_bytes: number | null;
			integrity: { at: number; ok: boolean; message: string } | null;
			events: DaemonEvent[];
	  };

export type SystemAction = 'install' | 'check' | 'restart' | 'rollback' | 'settings';

export type PlanAction = 'quarantine' | 'hardlink' | 'reflink' | 'symlink';

export type PlanOptions = {
	action: PlanAction;
	twins_min_size: number | null;
	dupes_min_size: number | null;
	included_min_size?: number | null;
	rules: Rules;
};

/** How to choose the copy to keep, criteria in order. */
export type Rules = {
	prefer: string[];
	avoid: string[];
	avoid_copy_names: boolean;
	tie: 'oldest' | 'newest' | 'shortest';
};

export type PlanStatus =
	'draft' | 'executing' | 'done' | 'partial' | 'undoing' | 'undone' | 'undo-partial' | 'purged';

export type PlanSummary = {
	id: number;
	created: number;
	status: PlanStatus;
	options: PlanOptions;
	groups: number;
	removals: number;
	bytes: number;
	done: number;
	failed: number;
	skipped: number;
	/** In the trash of the desktop: emptied there. */
	trashed: number;
	/** Copies replaced by a link, or to be. */
	linked: number;
	/** In the quarantine now. */
	quarantined: number;
	quarantined_bytes: number;
	/** When it was executed (its quarantine is purged some days after). */
	executed: number | null;
	/** The cart being filled. */
	cart: boolean;
};

/** What the pages can put in the cart. */
export type Addition =
	| { kind: 'files'; hash: string; keep?: number }
	| { kind: 'folders'; entries: number[]; keep?: number }
	| { kind: 'included'; dir: number; container: number }
	| { kind: 'photos'; keep: number; remove: number[] }
	/** Photos of one burst, or versions of one song. */
	| { kind: 'versions'; keep: number; remove: number[] }
	/** Every copy of the file goes (none kept). */
	| { kind: 'purge'; entry: number };

/** A copy, as an addition keeps or removes it. */
export type Copy = {
	entry_id: number;
	volume_id: number;
	volume?: string;
	path: string;
	/** Nanoseconds. */
	mtime: number;
};

export type Added = {
	added: boolean;
	bytes: number;
	reason: string | null;
	grp?: number;
	keep?: Copy;
	why?: KeepReason;
	remove?: Copy[];
	others?: Copy[];
};

/** One decision of the triage queue. */
export type TriageItem = {
	id: string;
	kind: 'folders' | 'files' | 'photos';
	addition: Addition;
	size: number;
	files: number;
	identical: boolean;
	proposal: Added;
	photos?: SimilarPhoto[];
};
export type TriageQueue = { items: TriageItem[]; total: number; dismissed: number };
export type TriageRequest = {
	which: 'all' | 'folders' | 'files' | 'photos';
	min_size: number;
	limit: number;
	skip: string[];
	system: boolean;
};

/** Big files as a list: one row per content, its copies together. */
export type BigCopy = {
	entry_id: number;
	path: string;
	volume: string;
	online: boolean;
	remote: boolean;
	/** Inside an application or a hidden folder. */
	system: boolean;
};
export type BigFile = {
	key: string;
	name: string;
	kind: 'video' | 'archive' | 'image' | 'audio' | 'other' | 'folder';
	size: number;
	/** Latest modification of a copy (nanoseconds). */
	mtime: number;
	copies: BigCopy[];
	system: boolean;
	/** Already in the cart: its group. */
	cart_grp?: number;
	/** Folders: files in them, and bytes that have a copy somewhere. */
	files?: number;
	elsewhere?: number;
	/** Contents deleted on purpose: when (seconds), and their digest. */
	deleted?: number;
	hash?: string;
};
export type BigList = {
	files: BigFile[];
	total: number;
	total_bytes: number;
	hidden_system: number;
};
export type BigRequest = {
	min_size: number;
	file_kind?: string;
	older_days?: number;
	system?: boolean;
	sort?: 'size' | 'oldest';
	offset?: number;
	limit?: number;
};

export type CartView = {
	plan: PlanSummary | null;
	checks: {
		disks: {
			volume_id: number;
			volume: string;
			node: string;
			items: number;
			bytes: number;
			online: boolean;
		}[];
		offline: number;
		kept_on_removable: number;
		/** Files every copy of which goes. */
		purges: number;
		/** Folders deleted with all they hold. */
		folders: number;
		/** Copies that can become each kind of link. */
		links: Record<Exclude<PlanAction, 'quarantine'>, number>;
	};
	entries: number[];
};

/** Contents deleted on purpose (every copy), remembered by their digest. */
export type DeletedView = {
	/** Found again, with their copies. */
	back: BigFile[];
	back_bytes: number;
	remembered: { hash: string; size: number; name: string; added: number; copies: number }[];
	total: number;
};

export type Settings = {
	quarantine_days: number;
	/** Copies of this machine go to the trash of its desktop. */
	trash: boolean;
	trash_available: boolean;
	keep_rules: Rules;
};

/** The space a disk's files take, day after day. */
export type UsageHistory = {
	volume_id: number;
	points: {
		/** Days since 1970. */
		day: number;
		files: number;
		bytes: number;
		dup_bytes: number;
		used: number | null;
	}[];
};

/** What a folder is for (see SPEC: folder roles). */
export type RoleName = 'sync' | 'backup' | 'reference' | 'important' | 'transit' | 'archive';
export const ROLES: RoleName[] = ['sync', 'backup', 'reference', 'important', 'transit', 'archive'];
/** Roles that need the other folder (the other side, or the original). */
export const PEER_ROLES: RoleName[] = ['sync', 'backup'];

export type PeerView = { entry_id: number; path: string; volume_id: number };

export type RoleView = {
	entry_id: number;
	role: RoleName;
	path: string;
	volume_id: number;
	online: boolean;
	peer: PeerView | null;
	added: number;
};

export type AlertKind =
	| 'sync_one_sided'
	| 'sync_diverged'
	| 'backup_missing'
	| 'single_copy'
	| 'transit_old'
	| 'archive_only_copy';

export type Alert = {
	kind: AlertKind;
	entry_id: number;
	path: string;
	peer_path: string | null;
	here: number;
	there: number;
	bytes: number;
	samples: string[];
	since: number | null;
};

export type Suggestion = {
	entry_id: number;
	path: string;
	role: RoleName;
	peer: PeerView | null;
	because: 'syncthing' | 'resilio' | 'nextcloud' | 'dropbox' | 'qsync' | 'name' | 'card_import';
};

export type Watch = { alerts: Alert[]; suggestions: Suggestion[] };

export type RecKind = 'twins' | 'big_files' | 'copy_names' | 'transit';

export type Recommendation = {
	id: string;
	kind: RecKind;
	reclaimable: number;
	groups: number;
	volumes: string[];
	samples: string[];
};

export type AddedAll = { added: number; skipped: number; bytes: number };

/** Where a setting applies (Global › Machine › Disk › Folder). */
export type Scope =
	| { kind: 'global' }
	| { kind: 'node'; id: number }
	| { kind: 'volume'; id: number }
	| { kind: 'dir'; id: number };

/** Settings of one scope; unset: inherited. */
export type Local = { min_file_size?: number; ignore?: string[] };

export type LocalsView = {
	scopes: { scope: Scope; label: string; local: Local }[];
	nodes: [number, string][];
	volumes: [number, string][];
	volume_nodes: [number, number][];
	ignored: {
		volumes: Record<string, IgnoredCount>;
		dirs: Record<string, IgnoredCount>;
	};
	applying: boolean;
};

export type IgnoredCount = {
	small_files: number;
	small_bytes: number;
	named_files: number;
	named_bytes: number;
};

export type PlanItem = {
	id: number;
	grp: number;
	kind: 'twin' | 'dupe' | 'included' | 'similar' | 'purge';
	op: 'keep' | PlanAction;
	entry_id: number;
	volume_id: number;
	path: string;
	is_dir: boolean;
	/** What removing it frees (0: other hard links keep the data). */
	bytes: number;
	size: number;
	mtime: number;
	excluded: boolean;
	status: 'planned' | 'done' | 'skipped' | 'failed' | 'undone' | 'purged';
	message: string | null;
	dst: string | null;
	/** Kept copy: why this one. */
	reason: KeepReason | null;
};

export type KeepReason =
	| 'reference'
	| 'others_in_transit'
	| 'preferred'
	| 'others_avoided'
	| 'in_kept_folder'
	| 'not_a_copy_name'
	| 'oldest'
	| 'newest'
	| 'shortest'
	| 'first'
	| 'container'
	| 'chosen'
	| 'outside_cleaned'
	| 'best_picture';

export type PlanGroup = {
	grp: number;
	kind: 'twin' | 'dupe' | 'included' | 'similar' | 'purge';
	excluded: boolean;
	bytes: number;
	items: PlanItem[];
};

export type PlanView = { summary: PlanSummary; total_groups: number; groups: PlanGroup[] };

export type JobKind = 'execute' | 'undo' | 'purge';

export type NodeView = {
	id: number;
	device_id: string;
	name: string;
	address: string | null;
	last_seen: number | null;
	last_sync: number | null;
	last_error: string | null;
	sync_seq: number;
	volumes: number;
	files: number;
	bytes: number;
	activity: {
		state: 'syncing' | 'scanning' | 'comparing' | 'updating';
		since: number;
		detail: string;
	} | null;
	/** As of its last sync (unknown until then). */
	agent: {
		version: string;
		os: string;
		arch: string;
		/** Empty before 0.1.12: cannot be updated from the hub. */
		target: string;
		supervised: boolean;
		/** Started with --allow-actions: the hub may change its files. */
		actions: boolean;
		/** Empty before 0.1.52. */
		ffmpeg: '' | 'full' | 'limited' | 'missing';
		/** Bytes, now and at most; 0: not known. */
		memory: number;
		memory_peak: number;
	} | null;
	/** Similar photos: how fast it read pictures since the hub started. */
	speed: { pictures: number; seconds: number } | null;
	/** A place without Gemello: may copies be removed there? null: never. */
	writable: boolean | null;
	/** Last update sent: the version, or why not. */
	update: { at: number; ok: boolean; message: string } | null;
};

/** Pairing accepted on the agent's own page. */
export type Asked =
	| { state: 'code' | 'refused' | 'expired' }
	| { state: 'waiting'; page_port: number }
	| { state: 'accepted'; id: number; name: string };

export type Discovered = { name: string; device_id: string; addr: string; version: string };
export type NodesView = {
	hub_device_id: string;
	hub_version: string;
	nodes: NodeView[];
	discovered: Discovered[];
};

export type JobView = {
	kind: JobKind;
	plan_id: number;
	started: number;
	finished: number | null;
	/** Its turn comes after the operation under way. */
	waiting: boolean;
	total: number;
	done: number;
	current: string;
	report: {
		done: number;
		skipped: number;
		failed: number;
		bytes: number;
		warnings: string[];
	} | null;
	error: string | null;
} | null;

export type FolderMode = 'pending' | 'watching' | 'polling' | 'offline';
export type FolderReason =
	'disabled' | 'network_fs' | 'too_many_dirs' | 'watch_limit' | 'watch_failed';

export type Folder = {
	id: number;
	path: string;
	added: number;
	last_scan: number | null;
	last_error: string | null;
	mode: FolderMode;
	reason: FolderReason | null;
	scanning: { dirs: number; files: number; bytes: number } | null;
	pending: number;
	next_scan: number | null;
	dirs: number | null;
	watched: number;
};

export type Activity =
	| { phase: 'scanning'; key: number; stats: { dirs: number; files: number; bytes: number } }
	| { phase: 'watching'; key: number; dirs: number }
	| {
			phase: 'hashing';
			files_done: number;
			files_total: number;
			bytes_done: number;
			bytes_total: number;
	  }
	| { phase: 'analysing' };

export type FoldersView = {
	folders: Folder[];
	activity: Activity | null;
	analysing: boolean;
	last_analysis: number | null;
	watch_budget: number | null;
};

/** How a folder relates to the folders kept up to date. */
export type Coverage = 'folder' | 'inside' | 'contains' | 'excluded' | null;

export type BrowseDir = {
	name: string;
	path: string;
	/** Another disk is mounted here. */
	mount: boolean;
	coverage: Coverage;
	folder: number | null;
	/** Itself excluded (not merely inside an excluded folder). */
	exclusion: boolean;
	/** Followed, with excluded folders below. */
	partial: boolean;
};

export type Exclusions = {
	exclusions: string[];
	/** Excluded folders whose files are being removed from the index. */
	removing: string[];
};

export type ExclusionSuggestion = {
	path: string;
	kind: 'snapshots' | 'cache' | 'trash' | 'dev';
	bytes: number;
	files: number;
	dup_bytes: number;
};

export type BrowseView = {
	path: string;
	parent: string | null;
	coverage: Coverage;
	folder: number | null;
	dirs: BrowseDir[];
};

export type Disk = {
	mount_point: string;
	fs_uuid: string;
	label: string | null;
	fs_type: string;
	source: string;
	total_bytes: number | null;
	free_bytes: number | null;
	removable: boolean;
	network: boolean;
	coverage: Coverage;
	folder: number | null;
};

/** Error returned when adding a folder. */
export class FolderError extends Error {
	constructor(
		public code: string,
		public path: string | null,
		detail: string
	) {
		super(detail);
	}
}

async function get<T>(path: string, params: Record<string, string | number> = {}): Promise<T> {
	const qs = new URLSearchParams(Object.entries(params).map(([k, v]) => [k, String(v)]));
	const url = qs.size ? `${path}?${qs}` : path;
	const r = await fetch(url);
	if (!r.ok) throw new Error(`${r.status} ${(await r.text()) || r.statusText}`);
	return r.json();
}

/** This machine's own files, shown to other machines. */
export type Machine = { id: string; name: string; from?: string };
export type ShareView = {
	state: 'off' | 'starting' | 'on' | 'failed';
	error: string | null;
	/** Turned on from the command line (a NAS). */
	forced: boolean;
	name: string;
	/** Other machines may change files, while file actions are on. */
	changes: boolean;
	/** Tags, roles and sorting decisions are exchanged with paired machines. */
	decisions: boolean;
	port: number;
	machines: Machine[];
	asking: Machine[];
};

async function send(method: string, path: string, body?: unknown): Promise<Response> {
	const r = await fetch(path, {
		method,
		// Proves the request comes from Gemello's own pages (see hub auth).
		headers:
			body === undefined
				? { 'x-gemello': '1' }
				: { 'x-gemello': '1', 'content-type': 'application/json' },
		body: body === undefined ? undefined : JSON.stringify(body)
	});
	if (!r.ok) throw new Error((await r.text()) || `${r.status} ${r.statusText}`);
	return r;
}

async function post(path: string, body?: unknown): Promise<void> {
	await send('POST', path, body);
}

/** One row of the explorer: a folder or a file. */
export type FileItem = {
	entry_id: number;
	name: string;
	dir: boolean;
	size: number;
	/** Nanoseconds. */
	mtime: number;
	/** Folders: files inside (all levels) and their size in double. */
	files?: number;
	dup_bytes?: number;
	/** Files: copies of the content, this one included; absent when unknown. */
	copies?: number;
	/** Files: other disks holding a copy. */
	elsewhere?: string[];
};
export type Listing = {
	entry_id: number;
	volume_id: number;
	volume: string;
	path: string;
	online: boolean;
	remote: boolean;
	crumbs: { entry_id: number; name: string }[];
	items: FileItem[];
	total: number;
	truncated: boolean;
};
/** One criterion of a search, as the hub understood it. */
export type FindTerm = {
	text: string;
	key:
		| 'name'
		| 'type'
		| 'size'
		| 'date'
		| 'dup'
		| 'copies'
		| 'on'
		| 'tag'
		| 'is'
		| 'backup'
		| 'taken'
		| 'camera'
		| 'artist'
		| 'album'
		| 'duration'
		| 'place';
	error?: 'unknown_key' | 'bad_value' | 'no_disk' | 'no_tag';
};
export type FindHit = FileItem & {
	path: string;
	volume: string;
	online: boolean;
	remote: boolean;
	parent?: number;
};
export type Found = { terms: FindTerm[]; hits: FindHit[]; more: boolean };
export type SavedSearch = { name: string; query: string };
export type ListFilter = 'all' | 'dup' | 'unique';
export type ListSort = 'name' | 'size' | 'date';
export type EntryCopy = {
	entry_id: number;
	path: string;
	volume: string;
	online: boolean;
	remote: boolean;
	mtime: number;
};
export type EntryDetails = {
	entry_id: number;
	name: string;
	dir: boolean;
	size: number;
	mtime: number;
	path: string;
	volume: string;
	online: boolean;
	remote: boolean;
	hash?: string;
	copies?: number;
	others: EntryCopy[];
	/** When a scan last saw it change (seconds). */
	changed_seen?: number;
	files?: number;
	dup_bytes?: number;
	/** Folders with hard links: the sum of the sizes (`size` counts them once), and what
	 *  deleting the folder frees; absent when it is the same. */
	apparent?: number;
	freed?: number;
	/** What happened to it and its contents, latest first (files). */
	history: HistoryEvent[];
	/** What a photo, song or video says of itself, once read. */
	meta?: MediaMeta | null;
};
export type HistoryEvent = {
	kind: 'checked' | 'damaged' | 'replaced' | 'was_at' | 'deleted';
	/** Seconds. */
	at: number;
	path?: string;
	size?: number;
};

/** Fingerprints of every file, checked again from time to time. */
export type BackgroundConfig = { enabled: boolean; verify_days: number; mib_per_s: number };
export type BackgroundView = {
	config: BackgroundConfig;
	files: number;
	hashed: number;
	checked: number;
	damaged: number;
	live: {
		running: boolean;
		paused: boolean;
		current?: string | null;
		hashed: number;
		verified: number;
		damaged: number;
		bytes: number;
	};
};
export type DamagedFile = {
	entry_id: number;
	name: string;
	path: string;
	volume: string;
	size: number;
	mtime: number;
	/** Seconds. */
	seen: number;
	/** Intact copies elsewhere. */
	copies: EntryCopy[];
};
export type HaveStatus = 'new' | 'need_hash' | 'have' | 'deleted' | 'had' | 'unsure' | 'empty';
export type HaveAnswer = {
	status: HaveStatus;
	copies?: EntryCopy[];
	/** [where, until (seconds)]. */
	past?: [string, number][];
	deleted?: number;
};

/** What a photo, song or video says of itself. */
export type MediaMeta = {
	/** Civil time written by the camera, seconds (no time zone). */
	taken?: number | null;
	camera?: string | null;
	width?: number | null;
	height?: number | null;
	duration?: number | null;
	artist?: string | null;
	album?: string | null;
	title?: string | null;
	year?: number | null;
	track?: number | null;
	lat?: number | null;
	lon?: number | null;
};
export type LibrarySummary = {
	photos: number;
	videos: number;
	tracks: number;
	artists: number;
	albums: number;
	located: number;
};
export type Shot = {
	entry_id: number;
	name: string;
	size: number;
	/** When it was taken, else the file's date (seconds). */
	when: number;
	taken: boolean;
	width?: number | null;
	height?: number | null;
	duration?: number | null;
	camera?: string | null;
	copies: number;
};
export type Shots = {
	years: { year: number; count: number }[];
	/** An empty name: unknown. */
	cameras: { camera: string; count: number }[];
	formats: FormatCount[];
	disks: DiskCount[];
	months: { month: string; count: number }[];
	/** `burst`: photos of the burst it stands for. */
	items: (Shot & { burst?: number })[];
	total: number;
	/** Where the next page starts. */
	next?: [number, number];
	/** Small undated pictures left out. */
	small: number;
	/** Those of hidden and application folders left out. */
	system: number;
	/** Those with a place. */
	located: number;
};
/** An empty format: no extension. */
export type FormatCount = { format: string; count: number };
export type DiskCount = { id: number; name: string; count: number };
/** Criteria on the files themselves: photos, videos and music. */
export type FileFilter = {
	min_size?: number;
	max_size?: number;
	min_seconds?: number;
	max_seconds?: number;
	format?: string;
	disk?: number;
	/** With other copies, or the only one. */
	dup?: boolean;
};
export type Music = { total: number; formats: FormatCount[]; disks: DiskCount[] };
/** Which photos (or videos). */
export type ShotFilter = FileFilter & {
	video: boolean;
	min_pixels?: number;
	max_pixels?: number;
	/** The longest side. */
	min_side?: number;
	max_side?: number;
	/** With the date it was taken, or without. */
	dated?: boolean;
	year?: number;
	camera?: string;
	/** West, south, east, north. */
	area?: string;
	small?: boolean;
	system?: boolean;
};
/** Photos taken close to each other. */
export type Place = {
	lat: number;
	lon: number;
	count: number;
	entry_id: number;
	/** West, south, east, north. */
	area: [number, number, number, number];
};
/** A song there are several versions of, best first. */
export type Song = {
	artist: string;
	title: string;
	versions: {
		entries: number[];
		name: string;
		path: string;
		album?: string | null;
		seconds: number;
		size: number;
		format: string;
		kbps: number;
		lossless: boolean;
	}[];
	bytes: number;
};
export type SongList = { total: number; bytes: number; songs: Song[] };
export type Artist = { name: string | null; albums: number; tracks: number; seconds: number };
export type Album = {
	artist: string | null;
	name: string | null;
	year: number | null;
	tracks: number;
	seconds: number;
	cover: number;
};
export type Track = {
	entry_id: number;
	name: string;
	title: string | null;
	artist: string | null;
	album: string | null;
	track: number | null;
	year: number | null;
	duration: number | null;
	size: number;
};

/** Updates of a supervised hub (null: the daemon's flags apply). */
export type UpdateSettings = { policy: 'notify' | 'auto' | 'off'; check_minutes: number };

/** How the hub works (System page). */
export type HubOptions = {
	/** Files may be changed: plans executed, files renamed, moved, copied. */
	actions: boolean;
	/** Folders are watched for changes (applies at the next start). */
	watch: boolean;
};

/** File operations, queued and run one at a time by the hub. */
export type OpKind = 'rename' | 'renames' | 'mkdir' | 'move' | 'copy' | 'merge' | 'undo';
export type OpStatus =
	'proposed' | 'queued' | 'running' | 'done' | 'failed' | 'cancelled' | 'undone';
export type FileOp = {
	id: number;
	kind: OpKind;
	status: OpStatus;
	src?: string | null;
	dest?: string | null;
	name?: string | null;
	subdir?: string | null;
	result?: string | null;
	bytes: number;
	/** Files renamed at once. */
	count?: number | null;
	message?: string | null;
	created: number;
	finished?: number | null;
	rule?: string | null;
	undo_of?: number | null;
	can_undo: boolean;
};
export type OpsView = {
	ops: FileOp[];
	/** The running operation and the bytes it has copied. */
	running: [number, number] | null;
	/** Operations can run (--allow-actions). */
	actions: boolean;
};
export type RenameRequest = {
	folder?: number;
	entries?: number[];
	except: number[];
	pattern: string;
	find: string;
	replace: string;
	start: number;
	order: 'name' | 'date';
	case: 'keep' | 'lower' | 'upper';
};
export type RenameLine = { entry_id: number; from: string; to: string; invalid: boolean };
export type NewOp = {
	kind: 'rename' | 'mkdir' | 'move' | 'copy';
	entry?: number;
	dest?: number;
	name?: string;
};
export type SortBy = 'none' | 'year' | 'month';
export type RuleAction =
	{ do: 'move' | 'copy'; to: number; sort: SortBy } | { do: 'tag'; tag: number };
export type Rule = {
	id: number;
	name: string;
	enabled: boolean;
	under?: number | null;
	query: string;
	action: RuleAction;
	auto: boolean;
};
export type RuleView = Rule & {
	last_run?: number | null;
	handled: number;
	under_path?: string | null;
	to_path?: string | null;
};

/** A tag: built in (`protected`, `keep`) or the user's own. */
export type Tag = {
	id: number;
	name: string;
	color?: string;
	builtin?: 'protected' | 'keep';
	contents: number;
	folders: number;
};
/** A tag on an entry: its own, or from a folder above. */
export type TagOn = { tag: number; inherited?: boolean };
export type Tagged = {
	folders: { entry_id: number; path: string; online: boolean }[];
	files: {
		entry_id: number | null;
		path: string | null;
		size: number;
		copies: number;
		hash: string;
	}[];
	more: number;
};

/** What is inside a file the browser cannot show by itself. */
export type Peek =
	| { kind: 'text'; text: string; truncated: boolean }
	| {
			kind: 'archive';
			entries: { name: string; size: number; dir: boolean }[];
			total: number;
			bytes: number;
	  }
	| { kind: 'media'; duration: number | null; format: string | null; streams: string[] }
	| { kind: 'none' };

/** Query parameters without those left out. */
const defined = (o: object) =>
	Object.fromEntries(
		Object.entries(o)
			.filter(([, v]) => v !== undefined)
			.map(([k, v]) => [k, typeof v === 'number' ? v : String(v)])
	) as Record<string, string | number>;

export const api = {
	system: () => get<SystemStatus>('/api/system'),
	systemRequest: (action: SystemAction, version?: string) =>
		post('/api/system/request', { action, version }),
	compare: (a: number, b: number, limit = 5000) =>
		get<Comparison | null>('/api/compare', { a, b, limit }),
	search: (q: string) => get<SearchHit[]>('/api/search', { q }),
	emptyDirs: () => get<EmptyDirs>('/api/empty'),
	previewUrl: (id: number) => `/api/preview/${id}`,
	thumbUrl: (id: number, large = false) => `/api/thumb/${id}${large ? '?size=large' : ''}`,
	/** A file's contents (in parts, for players). */
	fileUrl: (id: number) => `/api/file/${id}`,
	elsewhere: (id: number) => get<Elsewhere | null>(`/api/elsewhere/${id}`),
	/** Inside a file: a document's text, an archive's list, a video's facts. */
	peek: (id: number) => get<Peek>(`/api/peek/${id}`),
	tags: () => get<Tag[]>('/api/tags'),
	tagCreate: async (name: string, color?: string) =>
		(await (await send('POST', '/api/tags', { name, color })).json()) as { id: number },
	tagUpdate: (id: number, name: string, color?: string) =>
		send('PUT', `/api/tags/${id}`, { name, color }),
	tagDelete: (id: number) => send('DELETE', `/api/tags/${id}`),
	/** Puts a tag on (or takes it off) files (every copy) and folders. */
	tagApply: async (id: number, entries: number[], on: boolean) =>
		(await (await send('POST', `/api/tags/${id}/apply`, { entries, on })).json()) as {
			files: number;
			folders: number;
			unreadable: number;
		},
	tagsOf: async (entries: number[]) =>
		(await (await send('POST', '/api/tags/of', { entries })).json()) as Record<string, TagOn[]>,
	tagFolders: () => get<[number, number][]>('/api/tags/folders'),
	tagItems: (id: number, limit = 200) => get<Tagged>(`/api/tags/${id}/items`, { limit }),
	untagContent: (id: number, hash: string) => send('DELETE', `/api/tags/${id}/content/${hash}`),
	similar: (distance: number) => get<SimilarView>('/api/similar', { distance }),
	scanSimilar: () => post('/api/similar/scan'),
	/** Fingerprint counts and a running analysis, without the groups. */
	similarStatus: () => get<SimilarView>('/api/similar', { distance: 6, limit: 0 }),
	config: () =>
		get<{
			version: string;
			allow_actions: boolean;
			auth_required: boolean;
			authenticated: boolean;
			qts_sso: boolean;
			qts_port: number | null;
			/** Files can be shown in this machine's file manager. */
			reveal?: boolean;
		}>('/api/config'),
	/** Shows a path in the file manager of the hub's machine. */
	reveal: (path: string) => post('/api/reveal', { path }),
	login: (key: string) => post('/api/login', { key }),
	logout: () => post('/api/logout'),
	plans: () => get<PlanSummary[]>('/api/plans'),
	createPlan: async (o: PlanOptions) =>
		(await (await send('POST', '/api/plans', o)).json()) as { id: number },
	plan: (id: number, offset = 0, limit = 50) =>
		get<PlanView>(`/api/plans/${id}`, { offset, limit }),
	deletePlan: (id: number) => send('DELETE', `/api/plans/${id}`),
	setExcluded: (id: number, grp: number, excluded: boolean) =>
		post(`/api/plans/${id}/groups/${grp}`, { excluded }),
	setKeeper: (id: number, item_id: number) => post(`/api/plans/${id}/keep`, { item_id }),
	startJob: (id: number, kind: JobKind) => post(`/api/plans/${id}/${kind}`),
	job: () => get<JobView>('/api/job'),
	cart: () => get<CartView>('/api/cart'),
	cartAdd: async (a: Addition) => (await (await send('POST', '/api/cart', a)).json()) as Added,
	cartRemove: (grp: number) => send('DELETE', `/api/cart/${grp}`),
	forgetVolume: (id: number) => send('DELETE', `/api/volumes/${id}`),
	cartClean: async (dir: number) =>
		(await (await send('POST', '/api/cart/clean', { dir })).json()) as AddedAll,
	deleted: () => get<DeletedView>('/api/deleted'),
	forgetDeleted: (hash: string) => send('DELETE', `/api/deleted/${hash}`),
	big: (r: BigRequest) =>
		get<BigList>(
			'/api/big',
			Object.fromEntries(
				Object.entries(r).filter(([, v]) => v !== undefined && v !== '' && v !== false)
			) as Record<string, string | number>
		),
	bigFolders: (r: BigRequest) =>
		get<BigList>(
			'/api/big/folders',
			Object.fromEntries(
				Object.entries(r).filter(([, v]) => v !== undefined && v !== '' && v !== false)
			) as Record<string, string | number>
		),
	triage: async (r: TriageRequest) =>
		(await (await send('POST', '/api/triage', r)).json()) as TriageQueue,
	notDuplicate: (id: string) => post('/api/triage/dismiss', { id }),
	undoNotDuplicate: (id: string) => post('/api/triage/undismiss', { id }),
	/** What becomes of the copies: removed, or links where that is possible. */
	cartAction: (action: PlanAction) => send('PUT', '/api/cart', { action }),
	cartClear: () => send('DELETE', '/api/cart'),
	cartExecute: () => post('/api/cart/execute'),
	settings: () => get<Settings>('/api/settings'),
	locals: () => get<LocalsView>('/api/settings/local'),
	setLocal: (scope: Scope, local: Local) => send('PUT', '/api/settings/local', { scope, local }),
	roles: () => get<RoleView[]>('/api/roles'),
	setRole: (entry: number, role: RoleName, peer: number | null) =>
		send('PUT', `/api/roles/${entry}`, { role, peer }),
	clearRole: (entry: number) => send('DELETE', `/api/roles/${entry}`),
	watch: () => get<Watch>('/api/watch'),
	dismissSuggestion: (entry: number) => post(`/api/suggestions/${entry}/dismiss`),
	recommendations: () => get<Recommendation[]>('/api/recommendations'),
	addRecommendation: async (id: string) =>
		(await (await send('POST', '/api/recommendations', { id })).json()) as AddedAll,
	saveSettings: (s: Settings) => send('PUT', '/api/settings', s),
	nodes: () => get<NodesView>('/api/nodes'),
	pairNode: async (line: string) =>
		(await (await send('POST', '/api/nodes', { line })).json()) as {
			id: number;
			name: string;
			device_id: string;
		},
	askNode: async (d: Discovered, start: boolean) =>
		(await (
			await send('POST', '/api/nodes/ask', { addr: d.addr, device_id: d.device_id, start })
		).json()) as Asked,
	/** A place without Gemello: checked, then listed. */
	addSource: async (s: Source) => {
		const r = await fetch('/api/sources', {
			method: 'POST',
			headers: { 'x-gemello': '1', 'content-type': 'application/json' },
			body: JSON.stringify(s)
		});
		if (r.status === 409) throw new UnknownCertificate((await r.json()).certificate);
		if (!r.ok) throw new Error((await r.text()) || `${r.status} ${r.statusText}`);
		return (await r.json()) as { id: number; name: string };
	},
	/** May copies be removed there? */
	allowSource: (id: number, writable: boolean) => send('PUT', `/api/sources/${id}`, { writable }),
	nodeAction: (id: number, action: 'sync' | 'scan' | 'update') =>
		post(`/api/nodes/${id}/${action}`),
	removeNode: (id: number) => send('DELETE', `/api/nodes/${id}`),
	share: () => get<ShareView>('/api/share'),
	setShare: (c: { name?: string; on?: boolean; changes?: boolean; decisions?: boolean }) =>
		send('PUT', '/api/share', c),
	answerShare: (id: string, accept: boolean) => post('/api/share/answer', { id, accept }),
	unpairShare: (id: string) => send('DELETE', `/api/share/machines/${encodeURIComponent(id)}`),
	folders: () => get<FoldersView>('/api/folders'),
	addFolder: async (path: string) => {
		const r = await fetch('/api/folders', {
			method: 'POST',
			headers: { 'x-gemello': '1', 'content-type': 'application/json' },
			body: JSON.stringify({ path })
		});
		if (r.status === 400) {
			const e = (await r.json()) as { code: string; path: string | null; detail: string };
			throw new FolderError(e.code, e.path, e.detail);
		}
		if (!r.ok) throw new Error((await r.text()) || `${r.status} ${r.statusText}`);
		return (await r.json()) as { id: number; path: string };
	},
	exclusions: () => get<Exclusions>('/api/exclusions'),
	exclusionSuggestions: () => get<ExclusionSuggestion[]>('/api/exclusions/suggestions'),
	exclude: async (path: string) => {
		const r = await fetch('/api/exclusions', {
			method: 'POST',
			headers: { 'x-gemello': '1', 'content-type': 'application/json' },
			body: JSON.stringify({ path })
		});
		if (r.status === 400) {
			const e = (await r.json()) as { code: string; path: string | null; detail: string };
			throw new FolderError(e.code, e.path, e.detail);
		}
		if (!r.ok) throw new Error((await r.text()) || `${r.status} ${r.statusText}`);
	},
	include: (path: string) => send('DELETE', '/api/exclusions', { path }),
	removeFolder: (id: number, forget: boolean) =>
		send('DELETE', `/api/folders/${id}?forget=${forget}`),
	rescanFolders: () => post('/api/folders/rescan'),
	browse: (path?: string) => get<BrowseView>('/api/fs', path ? { path } : {}),
	disks: () => get<Disk[]>('/api/disks'),
	summary: () => get<Summary>('/api/summary'),
	ls: (o: {
		node: number;
		sort?: ListSort;
		desc?: boolean;
		filter?: ListFilter;
		offset?: number;
		limit?: number;
	}) =>
		get<Listing | null>(
			'/api/ls',
			Object.fromEntries(
				Object.entries(o).filter(([, v]) => v !== undefined && v !== false && v !== 'all')
			) as Record<string, string | number>
		),
	entry: (id: number) => get<EntryDetails | null>(`/api/entry/${id}`),
	find: (q: string, o: { under?: number; sort?: ListSort; limit?: number } = {}) =>
		get<Found>('/api/find', {
			q,
			...Object.fromEntries(Object.entries(o).filter(([, v]) => v !== undefined))
		}),
	findCount: (q: string, under?: number) =>
		get<{ items: number; bytes: number }>(
			'/api/find/count',
			under === undefined ? { q } : { q, under }
		),
	library: () => get<LibrarySummary>('/api/library'),
	shots: (f: ShotFilter, after?: [number, number], limit = 300) =>
		get<Shots>('/api/library/shots', {
			...defined(f),
			limit,
			...(after ? { after: after.join(',') } : {})
		}),
	places: (f: ShotFilter, cell: number) =>
		get<Place[]>('/api/library/places', { ...defined(f), cell }),
	burst: (id: number) => get<Shot[]>(`/api/library/burst/${id}`),
	songVersions: () => get<SongList>('/api/library/songs'),
	music: (f: FileFilter) => get<Music>('/api/library/music', defined(f)),
	artists: (f: FileFilter) => get<Artist[]>('/api/library/artists', defined(f)),
	albums: (artist: string | null, f: FileFilter) =>
		get<Album[]>('/api/library/albums', {
			...defined(f),
			...(artist === null ? {} : { artist })
		}),
	tracks: (artist: string | null, album: string | null, f: FileFilter) =>
		get<Track[]>('/api/library/tracks', {
			...defined(f),
			...(artist === null ? {} : { artist }),
			...(album === null ? {} : { album })
		}),
	updates: () => get<UpdateSettings | null>('/api/updates'),
	setUpdates: (u: UpdateSettings) => send('PUT', '/api/updates', u),
	options: () => get<HubOptions & { watching: boolean }>('/api/options'),
	weekly: () =>
		get<{ week: Week | null; place: 'desktop' | 'qts' | null; on: boolean }>('/api/weekly'),
	/** The words of the notification; `null`: none. */
	setWeekly: (w: { title: string; text: string } | null) => send('PUT', '/api/weekly', w),
	setOptions: (o: HubOptions) => send('PUT', '/api/options', o),
	ops: () => get<OpsView>('/api/ops'),
	addOp: async (op: NewOp) => (await send('POST', '/api/ops', op)).json() as Promise<number>,
	renamePreview: async (r: RenameRequest) =>
		(await send('POST', '/api/ops/rename/preview', r)).json() as Promise<RenameLine[]>,
	rename: async (r: RenameRequest) =>
		(await send('POST', '/api/ops/rename', r)).json() as Promise<number>,
	usage: () => get<UsageHistory[]>('/api/usage'),
	planExportUrl: (id: number, format: 'csv' | 'json') => `/api/plans/${id}/export?format=${format}`,
	decideOps: (ids: number[], approve: boolean) => post('/api/ops/decide', { ids, approve }),
	cancelOp: (id: number) => post(`/api/ops/${id}/cancel`, {}),
	undoOp: (id: number) => post(`/api/ops/${id}/undo`, {}),
	rules: () => get<RuleView[]>('/api/rules'),
	saveRule: async (r: Rule) => (await send('POST', '/api/rules', r)).json() as Promise<number>,
	deleteRule: (id: number) => send('DELETE', `/api/rules/${id}`),
	runRule: async (id: number) =>
		(await send('POST', `/api/rules/${id}/run`, {})).json() as Promise<number>,
	searches: () => get<SavedSearch[]>('/api/searches'),
	background: () => get<BackgroundView>('/api/background'),
	setBackground: (c: BackgroundConfig) => send('PUT', '/api/background', c),
	damaged: () => get<DamagedFile[]>('/api/damaged'),
	acceptDamage: (id: number) => post(`/api/damaged/${id}/accept`, {}),
	have: async (asks: { size: number; hash?: string }[]) =>
		(await send('POST', '/api/have', asks)).json() as Promise<HaveAnswer[]>,
	setSearches: (list: SavedSearch[]) => send('PUT', '/api/searches', list),
	overview: () => get<Overview>('/api/overview'),
	dirs: (node: number, order: DirOrder) => get<DirChildren | null>('/api/dirs', { node, order }),
	tree: (node: number, depth = 2) => get<TreeView | null>('/api/tree', { node, depth, max: 40 }),
	twins: (p: { min_size?: number; offset?: number; limit?: number } = {}) =>
		get<Page<TwinGroup>>('/api/twins', p),
	dupes: (p: { min_size?: number; offset?: number; limit?: number } = {}) =>
		get<Page<DupGroup>>('/api/dupes', p),
	near: (p: { min_size?: number; offset?: number; limit?: number } = {}) =>
		get<Page<Near>>('/api/near', p),
	alike: (kind: AlikeKind, offset = 0, limit = 50) =>
		get<AlikeList>('/api/alike', { kind, offset, limit }),
	/** Copies into a folder what only the other holds. */
	nearComplete: async (from: number, into: number) =>
		(await send('POST', '/api/near/complete', { from, into })).json() as Promise<number>,
	inclusions: (p: { min_size?: number; offset?: number; limit?: number } = {}) =>
		get<Page<Inclusion>>('/api/inclusions', p)
};
