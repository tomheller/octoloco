// The file tree of a review: folders first, chains of single folders joined.
export interface TreeFile { path: string }
/** With what Rust says about reading it (U71). */
export interface RankedFile extends TreeFile { kind: string; rank: number }
export type TreeRow<F> =
  | { t: "dir"; path: string; name: string; depth: number; count?: number }
  | { t: "file"; file: F; name: string; depth: number; dir?: string };

interface Dir<F> { dirs: Map<string, Dir<F>>; files: F[] }

const byName = (a: string, b: string) => a.localeCompare(b, "en", { numeric: true });

/** The rows to show. Files inside a folder in `closed` are left out. */
export function treeRows<F extends TreeFile>(files: readonly F[], closed: ReadonlySet<string> = new Set()): TreeRow<F>[] {
  const root: Dir<F> = { dirs: new Map(), files: [] };
  for (const f of files) {
    let d = root;
    for (const part of f.path.split("/").slice(0, -1)) {
      let next = d.dirs.get(part);
      if (!next) d.dirs.set(part, (next = { dirs: new Map(), files: [] }));
      d = next;
    }
    d.files.push(f);
  }
  const rows: TreeRow<F>[] = [];
  const walk = (dir: Dir<F>, prefix: string, depth: number) => {
    for (const [first, start] of [...dir.dirs].sort((a, b) => byName(a[0], b[0]))) {
      let name = first;
      let d = start;
      while (d.files.length === 0 && d.dirs.size === 1) {
        const [[part, only]] = d.dirs;
        name += `/${part}`;
        d = only;
      }
      const path = prefix + name;
      rows.push({ t: "dir", path, name, depth });
      if (!closed.has(path)) walk(d, `${path}/`, depth + 1);
    }
    for (const f of [...dir.files].sort((a, b) => byName(a.path, b.path))) rows.push({ t: "file", file: f, name: f.path.split("/").pop()!, depth });
  };
  walk(root, "", 0);
  return rows;
}

/** The files in the order the tree shows them, folders open or not. */
export const treeOrder = <F extends TreeFile>(files: readonly F[]): F[] =>
  treeRows(files).flatMap((r) => (r.t === "file" ? [r.file] : []));

const GROUPS: readonly [kind: string, name: string][] = [["core", "Read first"], ["test", "Tests"], ["docs", "Docs"], ["generated", "Generated and lockfiles"]];
/** The key of a group in the set of closed folders; no path starts so. */
export const groupKey = (kind: string) => `//${kind}`;

/** The files in the suggested reading order. */
export const readingOrder = <F extends RankedFile>(files: readonly F[]): F[] => [...files].sort((a, b) => a.rank - b.rank);

/** The rows to show in the reading order: one group per kind of file. */
export function readingRows<F extends RankedFile>(files: readonly F[], closed: ReadonlySet<string> = new Set()): TreeRow<F>[] {
  const sorted = readingOrder(files);
  return GROUPS.flatMap(([kind, name]): TreeRow<F>[] => {
    const own = sorted.filter((f) => f.kind === kind);
    if (!own.length) return [];
    const path = groupKey(kind);
    const list = closed.has(path) ? [] : own.map((file): TreeRow<F> => ({ t: "file", file, name: file.path.split("/").pop()!, depth: 1, dir: file.path.split("/").slice(0, -1).join("/") }));
    return [{ t: "dir", path, name, depth: 0, count: own.length }, ...list];
  });
}
