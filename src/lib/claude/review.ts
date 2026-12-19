// Claude Code review hand-off: builds the claude://code/new link the Claude
// desktop app documents (support.claude.com, "Open Claude desktop with a link")
// and the prompt that goes with it. The prompt is only prefilled: Claude never
// sends it, the user reviews it and presses Enter. A folder from a link is
// always confirmed by the desktop app before it is used.
import { invoke } from "@tauri-apps/api/core";

export const REVIEW_KEY = "octoloco.claudeReview";
export const DEFAULT_TEMPLATE = "/code-review {url}";
/** Placeholders a custom prompt may use. */
export const PLACEHOLDERS: ReadonlyArray<[string, string]> = [
  ["{url}", "the pull request's web address"],
  ["{repo}", "owner/name"],
  ["{number}", "the PR number"],
  ["{title}", "the PR title"],
];

/** A ready-made agent definition to save as ~/.claude/agents/pr-reviewer.md. */
export const EXAMPLE_AGENT = `---
name: pr-reviewer
description: Reviews a GitHub pull request for correctness, risk and missing tests. Use when asked to review a PR.
tools: Read, Grep, Glob, Bash
---

You review pull requests. Given a PR URL:

1. Read the description and the diff (\`gh pr view <url>\`, \`gh pr diff <url>\`).
2. Check correctness first: logic errors, unhandled cases, broken invariants.
3. Then risk: security, data loss, migrations, public API changes.
4. Then tests: what changed behaviour is not covered.
5. Report findings most serious first, each with file and line. Say plainly when nothing is wrong.

Do not edit files and do not post to GitHub unless asked.
`;
export const EXAMPLE_TEMPLATE = "Use the pr-reviewer agent to review {url}";

export type ReviewMode = "builtin" | "custom";
export interface ReviewConfig {
  mode: ReviewMode;
  /** Used when mode is "custom". */
  template: string;
  /** A prompt for one repo ("owner/name"), used for its PRs whatever the mode is. */
  repos?: Record<string, string>;
}
export const DEFAULT_CONFIG: ReviewConfig = { mode: "builtin", template: EXAMPLE_TEMPLATE };

export interface PrVars {
  url: string;
  repo: string;
  number: number;
  title: string;
}

/** Only "owner/name" keys with a non-empty text survive; null when none do. */
function cleanRepos(v: unknown): Record<string, string> | null {
  if (typeof v !== "object" || v === null || Array.isArray(v)) return null;
  const out: Record<string, string> = {};
  for (const [k, t] of Object.entries(v)) {
    if (/^[^\s/]+\/[^\s/]+$/.test(k) && typeof t === "string" && t.trim() !== "") out[k] = t;
  }
  return Object.keys(out).length ? out : null;
}

/** One "owner/name: prompt" per line; lines that do not fit are ignored. */
export function parseRepoPrompts(text: string): Record<string, string> | undefined {
  const raw: Record<string, string> = {};
  for (const line of text.split("\n")) {
    const i = line.indexOf(":");
    if (i > 0) raw[line.slice(0, i).trim()] = line.slice(i + 1).trim();
  }
  return cleanRepos(raw) ?? undefined;
}

export function formatRepoPrompts(repos: Record<string, string> | undefined): string {
  return Object.entries(repos ?? {})
    .map(([k, t]) => `${k}: ${t}`)
    .join("\n");
}

export function loadReviewConfig(): ReviewConfig {
  try {
    const raw = localStorage.getItem(REVIEW_KEY);
    if (!raw) return { ...DEFAULT_CONFIG };
    const v = JSON.parse(raw) as Partial<ReviewConfig>;
    const repos = cleanRepos(v.repos);
    return {
      mode: v.mode === "custom" ? "custom" : "builtin",
      template: typeof v.template === "string" && v.template.trim() !== "" ? v.template : DEFAULT_CONFIG.template,
      ...(repos ? { repos } : {}),
    };
  } catch {
    return { ...DEFAULT_CONFIG };
  }
}

export function saveReviewConfig(c: ReviewConfig): boolean {
  try {
    localStorage.setItem(REVIEW_KEY, JSON.stringify(c));
    return true;
  } catch {
    return false;
  }
}

/** The text prefilled into the new session. Unknown {words} are left as typed. */
export function renderPrompt(config: ReviewConfig, vars: PrVars): string {
  const template = config.repos?.[vars.repo] ?? (config.mode === "custom" ? config.template : DEFAULT_TEMPLATE);
  const map: Record<string, string> = { url: vars.url, repo: vars.repo, number: String(vars.number), title: vars.title };
  return template.replace(/\{(url|repo|number|title)\}/g, (_, k: string) => map[k]);
}

/** claude://code/new with the prompt and, when there is a checkout, its folder. */
export function claudeLink(prompt: string, folder: string | null): string {
  const q = [`q=${encodeURIComponent(prompt)}`];
  if (folder && folder.trim() !== "") q.push(`folder=${encodeURIComponent(folder)}`);
  return `claude://code/new?${q.join("&")}`;
}

export function isClaudeLink(url: string): boolean {
  return url.startsWith("claude://code/new?");
}

export type OpenClaude = (url: string) => Promise<boolean>;

/** Hands a claude://code/new link to the OS; anything else is refused. */
export const openClaude: OpenClaude = async (url) => {
  if (!isClaudeLink(url)) return false;
  try {
    await invoke("plugin:opener|open_url", { url });
    return true;
  } catch {
    return false;
  }
};
