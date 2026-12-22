const UNITS = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];

export function bytes(n: number): string {
  if (n < 1024) return `${n} B`;
  let v = n;
  let u = 0;
  while (v >= 1024 && u < UNITS.length - 1) {
    v /= 1024;
    u++;
  }
  return `${v.toFixed(v < 10 ? 1 : 0)} ${UNITS[u]}`;
}

export function count(n: number): string {
  return n.toLocaleString("en-US");
}

export function percent(part: number, total: number): string {
  if (!total) return "0 %";
  const p = (100 * part) / total;
  return `${p < 1 && p > 0 ? p.toFixed(1) : Math.round(p)} %`;
}

export function ago(secs: number | null): string {
  if (!secs) return "never";
  const d = Date.now() / 1000 - secs;
  if (d < 90) return "just now";
  if (d < 3600) return `${Math.round(d / 60)} min ago`;
  if (d < 86400) return `${Math.round(d / 3600)} h ago`;
  return `${Math.round(d / 86400)} days ago`;
}

/** Splits a path into its parent and last component, for two-tone display. */
export function splitPath(p: string): [string, string] {
  const i = p.lastIndexOf("/");
  return i < 0 ? ["", p] : [p.slice(0, i + 1), p.slice(i + 1)];
}
