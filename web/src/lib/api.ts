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
  online: boolean;
  root_entry: number | null;
};

export type Summary = {
  files: number;
  bytes: number;
  dup_groups: number;
  dup_reclaimable: number;
  last_analysis: number | null;
  volumes: Volume[];
};

export type TreeNode = {
  entry_id: number | null;
  name: string;
  bytes: number;
  dup_bytes: number;
  files: number;
  children: TreeNode[];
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
  variant: number;
};

export type TwinGroup = {
  kind: "identical" | "same-content";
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
  hardlink: boolean;
};

export type DupGroup = {
  hash: string;
  size: number;
  reclaimable: number;
  files: DupFile[];
};

export type Page<T> = { total: number; reclaimable: number; items: T[] };

async function get<T>(
  path: string,
  params: Record<string, string | number> = {},
): Promise<T> {
  const qs = new URLSearchParams(
    Object.entries(params).map(([k, v]) => [k, String(v)]),
  );
  const url = qs.size ? `${path}?${qs}` : path;
  const r = await fetch(url);
  if (!r.ok) throw new Error(`${r.status} ${(await r.text()) || r.statusText}`);
  return r.json();
}

export const api = {
  summary: () => get<Summary>("/api/summary"),
  tree: (node: number, depth = 2) =>
    get<TreeView | null>("/api/tree", { node, depth, max: 40 }),
  twins: (p: { min_size?: number; offset?: number; limit?: number } = {}) =>
    get<Page<TwinGroup>>("/api/twins", p),
  dupes: (p: { min_size?: number; offset?: number; limit?: number } = {}) =>
    get<Page<DupGroup>>("/api/dupes", p),
};
