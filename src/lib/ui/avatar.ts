// Actor model for Avatar and reviewer chips (DESIGN.md "Human vs bot").

export type ActorKind = "user" | "team" | "bot";

export interface Actor {
  kind: ActorKind;
  login: string;
  /** Two letters; derived from the login when absent. */
  initials?: string;
}

/** A GitHub login that names a bot: "dependabot[bot]" or "foo-bot". */
export function isBotLogin(login: string | null | undefined): boolean {
  return typeof login === "string" && /(\[bot\]|-bot)$/i.test(login);
}

/** Actor for a plain login: bot by its suffix, human otherwise. */
export function actorFromLogin(login: string | null | undefined): Actor {
  const l = login ?? "unknown";
  return { kind: isBotLogin(l) ? "bot" : "user", login: l };
}

/** Two uppercase letters: first letters of two words, else the first two letters. */
export function initialsOf(login: string): string {
  const parts = login
    .replace(/\[bot\]$/i, "")
    .split(/[^A-Za-z0-9]+/)
    .filter(Boolean);
  if (parts.length === 0) return "?";
  if (parts.length === 1) return parts[0].slice(0, 2).toUpperCase();
  return (parts[0][0] + parts[1][0]).toUpperCase();
}

/** Stable tint number 1..6 for a login (the --av-N tokens). */
export function tintOf(login: string): number {
  let h = 0;
  for (const ch of login) h = (h * 31 + ch.charCodeAt(0)) >>> 0;
  return (h % 6) + 1;
}
