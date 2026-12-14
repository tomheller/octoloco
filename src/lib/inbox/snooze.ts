// Snooze presets (DESIGN.md "Snooze (s)"): 1h, 4h, Tomorrow 09:00, Next week,
// Custom; keys 1-5; Enter repeats the last used. Pure: the clock is an input.

export type SnoozeId = "1h" | "4h" | "tomorrow" | "week" | "custom";

export interface SnoozeOption {
  id: SnoozeId;
  key: string;
  label: string;
  /** What the time reads as ("in 1 hour", "Tue 09:00"); empty for Custom. */
  hint: string;
}

export const SNOOZE_IDS: readonly SnoozeId[] = ["1h", "4h", "tomorrow", "week", "custom"];
export const DEFAULT_SNOOZE: SnoozeId = "tomorrow";

const HOUR = 60 * 60 * 1000;
const DAYS = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

const iso = (ms: number) => new Date(ms).toISOString().replace(/\.\d{3}Z$/, "Z");

/** 09:00 local on the day `days` after `from`. */
function nineAm(from: number, days: number): number {
  const d = new Date(from);
  d.setDate(d.getDate() + days);
  d.setHours(9, 0, 0, 0);
  return d.getTime();
}

/** Next Monday 09:00 local, strictly after `from`. */
function nextWeek(from: number): number {
  const d = new Date(from);
  const add = ((8 - d.getDay()) % 7) || 7;
  return nineAm(from, add);
}

/** The UTC instant a preset snoozes until; null for Custom (the caller supplies it). */
export function snoozeUntil(id: SnoozeId, now: number): string | null {
  switch (id) {
    case "1h": return iso(now + HOUR);
    case "4h": return iso(now + 4 * HOUR);
    case "tomorrow": return iso(nineAm(now, 1));
    case "week": return iso(nextWeek(now));
    default: return null;
  }
}

export function snoozeOptions(now: number): SnoozeOption[] {
  const t = new Date(nineAm(now, 1));
  const w = new Date(nextWeek(now));
  return [
    { id: "1h", key: "1", label: "In 1 hour", hint: "" },
    { id: "4h", key: "2", label: "In 4 hours", hint: "" },
    { id: "tomorrow", key: "3", label: "Tomorrow 09:00", hint: DAYS[t.getDay()] },
    { id: "week", key: "4", label: "Next week", hint: `${DAYS[w.getDay()]} 09:00` },
    { id: "custom", key: "5", label: "Custom…", hint: "" },
  ];
}

/** A local "YYYY-MM-DDTHH:mm" from a datetime-local input as a UTC instant; null if unparsable or not in the future. */
export function customUntil(local: string, now: number): string | null {
  const t = Date.parse(local);
  return Number.isFinite(t) && t > now ? iso(t) : null;
}

export function lastSnooze(storage: Pick<Storage, "getItem"> | null): SnoozeId {
  const v = storage?.getItem("octoloco.snooze.last");
  return (SNOOZE_IDS as readonly string[]).includes(v ?? "") && v !== "custom" ? (v as SnoozeId) : DEFAULT_SNOOZE;
}
