// What a running review session tells the review view (U67), and whether it
// opens each PR's changes by itself.

export interface SessionState {
  /** The PR the session is on. */
  id: string;
  /** Its place in the queue, from 1. */
  at: number;
  total: number;
  /** Seconds spent so far, and the budget in seconds for a timed session. */
  elapsed: number;
  budget: number | null;
  paused: boolean;
  /**
   * Marks the current PR done in the inbox, or skipped, and moves on. After
   * the last one the session ends. False when it could not be marked.
   */
  next: (mark: "done" | "skipped") => Promise<boolean>;
}

const KEY = "octoloco.session.read";

/** Whether a session opens each PR in the review view; it does unless turned off. */
export function loadRead(): boolean {
  try {
    return localStorage.getItem(KEY) !== "0";
  } catch {
    return true;
  }
}

export function saveRead(on: boolean) {
  try {
    localStorage.setItem(KEY, on ? "1" : "0");
  } catch {
    // no storage: the choice lasts until the window closes
  }
}
