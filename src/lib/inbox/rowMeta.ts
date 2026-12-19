// Inbox row meta (U1; #73). Pure: the age, CI and review-decision glyphs and
// the diff size a row shows. Every status carries an icon name and a text
// label besides its tone, so none is told apart by colour alone (DESIGN.md
// "Never color-only"). The clock is an input, never read here.

export interface Glyph {
  /** Stable state name, for tests and data attributes. */
  state: string;
  /** Icon name in shell/Icon.svelte. */
  icon: string;
  /** Text for screen readers and the tooltip. */
  label: string;
  tone: "ok" | "fail" | "wait" | "attn" | "neutral";
}

/** Short age ("now", "5m", "3h", "2d", "4w", "1y") of an ISO time at `nowMs`; "" if unparsable. */
export function formatAge(iso: string | null | undefined, nowMs: number): string {
  if (typeof iso !== "string") return "";
  const t = Date.parse(iso);
  if (!Number.isFinite(t) || !Number.isFinite(nowMs)) return "";
  const s = Math.floor((nowMs - t) / 1000);
  if (s < 60) return "now";
  const m = Math.floor(s / 60);
  if (m < 60) return `${m}m`;
  const h = Math.floor(m / 60);
  if (h < 24) return `${h}h`;
  const d = Math.floor(h / 24);
  if (d < 7) return `${d}d`;
  if (d < 365) return `${Math.floor(d / 7)}w`;
  return `${Math.floor(d / 365)}y`;
}

const CI: Record<string, Glyph> = {
  SUCCESS: { state: "pass", icon: "cc", label: "CI passing", tone: "ok" },
  FAILURE: { state: "fail", icon: "xc", label: "CI failing", tone: "fail" },
  ERROR: { state: "fail", icon: "xc", label: "CI errored", tone: "fail" },
  PENDING: { state: "running", icon: "pend", label: "CI running", tone: "wait" },
};
const CI_NONE: Glyph = { state: "none", icon: "dash", label: "No CI", tone: "neutral" };

/** CI glyph from ci_state (SUCCESS, FAILURE, PENDING, ERROR; null = none stored). */
export function ciGlyph(ci: string | null | undefined): Glyph {
  return (typeof ci === "string" && Object.prototype.hasOwnProperty.call(CI, ci) ? CI[ci] : null) ?? CI_NONE;
}

const REVIEW: Record<string, Glyph> = {
  APPROVED: { state: "approved", icon: "check", label: "Approved", tone: "ok" },
  CHANGES_REQUESTED: { state: "changes", icon: "changes", label: "Changes requested", tone: "attn" },
  REVIEW_REQUIRED: { state: "required", icon: "eye", label: "Review required", tone: "wait" },
};

/** Review-decision glyph; null when none is stored or the value is unknown. */
export function reviewGlyph(decision: string | null | undefined): Glyph | null {
  return typeof decision === "string" && Object.prototype.hasOwnProperty.call(REVIEW, decision) ? REVIEW[decision] : null;
}

/** "+a" / "−d" parts, each only when that number is stored (0 is shown; null is not). */
export function diffParts(additions: number | null | undefined, deletions: number | null | undefined): { add: string | null; del: string | null } {
  const ok = (n: unknown): n is number => typeof n === "number" && Number.isFinite(n) && n >= 0;
  return { add: ok(additions) ? `+${additions}` : null, del: ok(deletions) ? `−${deletions}` : null };
}

/** "~13 min" for a stored review estimate; null when there is none (not review work) or it is not a positive number. Whole minutes up to an hour, then "~1.5 h". */
export function estLabel(min: number | null | undefined): string | null {
  if (typeof min !== "number" || !Number.isFinite(min) || min <= 0) return null;
  if (min >= 60) return `~${Math.round((min / 60) * 2) / 2} h`;
  return `~${Math.max(1, Math.round(min))} min`;
}

/** "3 new" for a positive count of events since the PR was last viewed; null for 0, null, undefined or anything else (U37). */
export function newEventsLabel(n: number | null | undefined): string | null {
  return typeof n === "number" && Number.isInteger(n) && n > 0 ? `${n} new` : null;
}
