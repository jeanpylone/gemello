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

export type DaemonEvent = {
  at: number;
  level: "info" | "warn" | "error";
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
        | "starting"
        | "running"
        | "probation"
        | "restarting"
        | "degraded"
        | "updating"
        | "stopping";
      policy: "notify" | "auto" | "off";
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

export type SystemAction = "install" | "check" | "restart" | "rollback";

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

async function post(path: string, body: unknown): Promise<void> {
  const r = await fetch(path, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
  });
  if (!r.ok) throw new Error(`${r.status} ${(await r.text()) || r.statusText}`);
}

export const api = {
  system: () => get<SystemStatus>("/api/system"),
  systemRequest: (action: SystemAction, version?: string) =>
    post("/api/system/request", { action, version }),
  summary: () => get<Summary>("/api/summary"),
  tree: (node: number, depth = 2) =>
    get<TreeView | null>("/api/tree", { node, depth, max: 40 }),
  twins: (p: { min_size?: number; offset?: number; limit?: number } = {}) =>
    get<Page<TwinGroup>>("/api/twins", p),
  dupes: (p: { min_size?: number; offset?: number; limit?: number } = {}) =>
    get<Page<DupGroup>>("/api/dupes", p),
};
