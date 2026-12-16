// "Report an issue": a link to the repo's bug form with the version and the
// operating system filled in. Nothing else is added (no repos, logs or
// settings): the person sees the whole form in the browser before sending.

const NEW_ISSUE = "https://github.com/tomheller/octoloco/issues/new";

/** A short OS name from the webview's user agent; "" when it is not recognised. */
export function systemName(userAgent: string): string {
  if (/Windows/i.test(userAgent)) return "Windows";
  if (/Macintosh|Mac OS X/i.test(userAgent)) return "macOS";
  if (/Linux|X11/i.test(userAgent)) return "Linux";
  return "";
}

/** The new-issue address with the bug form's version and system fields filled in. */
export function reportUrl(version: string, userAgent: string): string {
  const q = new URLSearchParams({ template: "bug_report.yml" });
  if (version) q.set("version", version);
  const system = systemName(userAgent);
  if (system) q.set("system", system);
  return `${NEW_ISSUE}?${q}`;
}
