// Sort and filter choices of the Repos and Worktrees views (U56). Pure, apart
// from remembering the choice between visits.

export interface Choice {
  value: string;
  label: string;
}

export const REPO_SHOW: Choice[] = [
  { value: "all", label: "All repos" },
  { value: "cloned", label: "Cloned" },
  { value: "uncloned", label: "Not cloned" },
  { value: "contributed", label: "Contributed to" },
];
export const REPO_SORT: Choice[] = [
  { value: "name", label: "Name" },
  { value: "pushed", label: "Last pushed" },
  { value: "prs", label: "Open PRs" },
];
export const TREE_SHOW: Choice[] = [
  { value: "all", label: "All worktrees" },
  { value: "contributed", label: "Contributed to" },
  { value: "closed", label: "PR merged or closed" },
  { value: "own", label: "Made by you" },
];
export const TREE_SORT: Choice[] = [
  { value: "repo", label: "Repo" },
  { value: "added", label: "Recently added" },
  { value: "branch", label: "Branch" },
];

interface Repo {
  name: string;
  local_path?: string | null;
  contributed?: boolean;
  pushed_at?: string | null;
  open_prs: number;
}

const byText = (a: string, b: string) => a.localeCompare(b, undefined, { sensitivity: "base", numeric: true });

export function showRepo(r: Repo, show: string): boolean {
  if (show === "cloned") return !!r.local_path;
  if (show === "uncloned") return !r.local_path;
  if (show === "contributed") return !!r.contributed;
  return true;
}

/** "name" is the order the backend lists them in, so it is left alone. */
export function sortRepos<T extends Repo>(repos: readonly T[], sort: string): T[] {
  if (sort === "name") return [...repos];
  return [...repos].sort((a, b) => {
    const first =
      sort === "pushed" ? byText(b.pushed_at ?? "", a.pushed_at ?? "")
      : b.open_prs - a.open_prs;
    return first || byText(a.name, b.name);
  });
}

interface Tree {
  id: number;
  repo?: string;
  branch: string;
  contributed?: boolean;
  pr_closed?: boolean;
  managed?: boolean;
  created_at?: string;
}

export function showTree(w: Tree, show: string): boolean {
  if (show === "contributed") return !!w.contributed;
  if (show === "closed") return !!w.pr_closed;
  if (show === "own") return w.managed === false;
  return true;
}

export function sortTrees<T extends Tree>(trees: readonly T[], sort: string): T[] {
  return [...trees].sort((a, b) => {
    const first =
      sort === "repo" ? byText(a.repo ?? "", b.repo ?? "")
      : sort === "branch" ? byText(a.branch, b.branch)
      : byText(b.created_at ?? "", a.created_at ?? "");
    return first || (sort === "added" ? b.id - a.id : a.id - b.id);
  });
}

/** The remembered choice under `key`, or the first one. */
export function recall(key: string, choices: readonly Choice[]): string {
  try {
    const v = localStorage.getItem(key);
    if (choices.some((c) => c.value === v)) return v as string;
  } catch {
    // storage unavailable: the default it is
  }
  return choices[0].value;
}

export function remember(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {
    // the choice lasts until the view closes
  }
}
