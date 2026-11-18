// Sidebar "gh status" entry: a short label and tone from the check_gh
// result. Pure; error codes only, never backend text.
import { code, isObj, type GhResultIn } from "./pill";

export interface GhEntry {
  label: string;
  tone: "ok" | "fail" | "wait";
}

export function ghEntry(gh: GhResultIn | null | undefined): GhEntry {
  if (!isObj(gh)) return { label: "gh · checking…", tone: "wait" };
  if ("ok" in gh && isObj(gh.ok)) {
    const s = gh.ok as Record<string, unknown>;
    if (s.installed === false) return { label: "gh · not installed", tone: "fail" };
    if (s.authenticated !== true) return { label: "gh · not authenticated", tone: "fail" };
    const user = typeof s.user === "string" && /^[A-Za-z0-9-]{1,39}$/.test(s.user) ? s.user : null;
    return { label: user ? `gh · ${user} · authenticated` : "gh · authenticated", tone: "ok" };
  }
  const c = "error" in gh ? code(gh.error) : null;
  if (c === "GhMissing") return { label: "gh · not installed", tone: "fail" };
  if (c === "NotAuthenticated") return { label: "gh · not authenticated", tone: "fail" };
  if (c === "RateLimited") return { label: "gh · rate-limited", tone: "wait" };
  if (c === "Network") return { label: "gh · offline", tone: "wait" };
  return { label: "gh · status unavailable", tone: "wait" };
}
