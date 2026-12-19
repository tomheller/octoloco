// Display helpers for the review session timer (U50). Pure.

/** "7:05" for 425 seconds; "1:02:03" past an hour. Negative or non-finite is "0:00". */
export function fmtClock(seconds: number): string {
  const s = Number.isFinite(seconds) && seconds > 0 ? Math.floor(seconds) : 0;
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const r = s % 60;
  const two = (n: number) => String(n).padStart(2, "0");
  return h > 0 ? `${h}:${two(m)}:${two(r)}` : `${m}:${two(r)}`;
}

/** "<1 min", "7 min", "1 h 5 min" for a span in seconds. */
export function fmtSpent(seconds: number): string {
  const s = Number.isFinite(seconds) && seconds > 0 ? seconds : 0;
  const m = Math.round(s / 60);
  if (m < 1) return "<1 min";
  if (m < 60) return `${m} min`;
  const h = Math.floor(m / 60);
  return m % 60 === 0 ? `${h} h` : `${h} h ${m % 60} min`;
}

/** Share of the budget used, 0 to 1 (capped); 0 when there is no budget. */
export function budgetShare(elapsedSeconds: number, budgetMinutes: number): number {
  if (!(budgetMinutes > 0) || !Number.isFinite(elapsedSeconds) || elapsedSeconds <= 0) return 0;
  return Math.min(1, elapsedSeconds / (budgetMinutes * 60));
}
