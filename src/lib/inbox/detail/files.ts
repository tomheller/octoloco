// Files changed (U9 part 9): pure helpers over get_pr_detail's files,
// files_total and files_truncated. No diff in v1: path and line counts only.
import type { PrFile } from "../../bindings";

export interface FilesView {
  files: readonly PrFile[];
  /** Lines added and deleted across the stored files. */
  additions: number;
  deletions: number;
  /** Files GitHub reports that are not stored; null when the list is whole. */
  hidden: number | null;
  /** True when the list is a prefix (stored flag, or the total says more). */
  truncated: boolean;
}

const count = (n: unknown) => (typeof n === "number" && Number.isFinite(n) && n > 0 ? Math.floor(n) : 0);

export function filesView(
  files: readonly PrFile[] | null | undefined,
  total: number | null | undefined,
  truncatedFlag: boolean | null | undefined,
): FilesView {
  const list = Array.isArray(files) ? files : [];
  const additions = list.reduce((s, f) => s + count(f.additions), 0);
  const deletions = list.reduce((s, f) => s + count(f.deletions), 0);
  const known = typeof total === "number" && Number.isFinite(total) ? Math.max(0, total - list.length) : null;
  const truncated = truncatedFlag === true || (known !== null && known > 0);
  return { files: list, additions, deletions, hidden: truncated ? known : null, truncated };
}

/** The note under a truncated list. */
export function hiddenNote(v: FilesView): string | null {
  if (!v.truncated) return null;
  if (v.hidden === null || v.hidden === 0) return "More files changed than are shown.";
  return `${v.hidden.toLocaleString("en-US")} more file${v.hidden === 1 ? "" : "s"} not shown.`;
}

const STATUS_WORD: Record<string, string> = {
  added: "added",
  removed: "removed",
  renamed: "renamed",
  copied: "copied",
};

/** A compact status word for unusual files; modified and changed show none. */
export function statusWord(status: string | null | undefined): string | null {
  return STATUS_WORD[(status ?? "").trim().toLowerCase()] ?? null;
}

/** Kinds of change that deserve a second look, with the label shown for each. */
export type RiskKind = "migration" | "dependencies" | "ci" | "security" | "config" | "infra";

export const RISK_LABEL: Record<RiskKind, string> = {
  migration: "Database migrations",
  dependencies: "Dependencies",
  ci: "CI workflows",
  security: "Auth or secrets",
  config: "Configuration",
  infra: "Build or deploy",
};

const RISK_ORDER: readonly RiskKind[] = ["migration", "security", "dependencies", "ci", "infra", "config"];

const LOCKFILES = /(^|\/)(package-lock\.json|pnpm-lock\.yaml|yarn\.lock|cargo\.lock|gemfile\.lock|poetry\.lock|go\.sum|composer\.lock)$/i;
const MANIFESTS = /(^|\/)(package\.json|cargo\.toml|go\.mod|gemfile|requirements[^/]*\.txt|pyproject\.toml|composer\.json)$/i;

/** The kind of risk a changed path signals, or null. Judged by the path alone. */
export function riskKind(path: string | null | undefined): RiskKind | null {
  const p = (path ?? "").trim().toLowerCase();
  if (p === "") return null;
  if (/(^|\/)(migrations?|db\/migrate)\//.test(p) || /\.sql$/.test(p)) return "migration";
  if (/(^|\/)(auth|oauth|security|crypto|secrets?|permissions?)[^/]*(\/|\.[a-z]+$)/.test(p) || /(^|\/)\.env/.test(p)) return "security";
  if (LOCKFILES.test(p) || MANIFESTS.test(p)) return "dependencies";
  if (/(^|\/)\.github\/workflows\//.test(p) || /(^|\/)(\.gitlab-ci\.yml|\.circleci\/|jenkinsfile)/.test(p)) return "ci";
  if (/(^|\/)(dockerfile[^/]*|docker-compose[^/]*\.ya?ml|terraform\/|helm\/|k8s\/|kubernetes\/)/.test(p) || /\.tf$/.test(p)) return "infra";
  if (/(^|\/)(config|settings)[^/]*\.(json|ya?ml|toml|ini)$/.test(p) || /\.(ya?ml|toml|ini)$/.test(p) && !p.includes("/")) return "config";
  return null;
}

/** Whether a path is a test file (a test directory, or a test/spec file name). */
export function isTestPath(path: string | null | undefined): boolean {
  const p = (path ?? "").trim().toLowerCase();
  return /(^|\/)(tests?|__tests__|spec|specs)\//.test(p) || /(\.|_)(test|spec)\.[a-z]+$/.test(p) || /(^|\/)test_[^/]*$/.test(p) || /_tests?\.[a-z]+$/.test(p);
}

/** Docs, images and lockfiles are not source: changing only them does not call for tests. */
function isSourcePath(path: string): boolean {
  const p = path.toLowerCase();
  if (isTestPath(p) || riskKind(p) === "dependencies" || riskKind(p) === "ci") return false;
  return /\.(ts|tsx|js|jsx|svelte|vue|rs|go|py|rb|java|kt|swift|c|cc|cpp|h|cs|php)$/.test(p);
}

export interface FilesInsights {
  /** Risk kinds present, in a fixed order, each with the paths that show it. */
  risks: { kind: RiskKind; paths: string[] }[];
  /** Source files changed while no test file did. */
  noTests: boolean;
}

/** What the stored files say beyond their counts: risky paths, and source changed without tests. */
export function filesInsights(files: readonly PrFile[] | null | undefined): FilesInsights {
  const list = Array.isArray(files) ? files : [];
  const byKind = new Map<RiskKind, string[]>();
  for (const f of list) {
    const k = riskKind(f.path);
    if (k) byKind.set(k, [...(byKind.get(k) ?? []), f.path]);
  }
  const risks = RISK_ORDER.filter((k) => byKind.has(k)).map((kind) => ({ kind, paths: byKind.get(kind) ?? [] }));
  const source = list.some((f) => isSourcePath(f.path));
  const tests = list.some((f) => isTestPath(f.path));
  return { risks, noTests: source && !tests };
}
