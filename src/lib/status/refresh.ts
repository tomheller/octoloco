// Refresh outcome messages (U17/S8). Every TriggerOutcome is a plain
// message: being refused (AlreadyRunning, Paused, NotDue) is an outcome,
// not an error. Only a failed call is an error, shown by typed code.
import type { TriggerOutcome } from "../bindings";

export interface RefreshMessage {
  outcome: TriggerOutcome | "Failed";
  text: string;
  tone: "ok" | "needs" | "wait" | "neutral" | "fail";
  isError: boolean;
}

const MESSAGES: Record<TriggerOutcome, Omit<RefreshMessage, "outcome" | "isError">> = {
  Started: { text: "Sync started.", tone: "needs" },
  AlreadyRunning: { text: "A sync is already running; it will finish on its own.", tone: "neutral" },
  Paused: { text: "Sync is paused: the rate limit is nearly used up. It resumes after the reset.", tone: "wait" },
  NotDue: { text: "Not due yet: the last sync was moments ago.", tone: "neutral" },
  Unavailable: { text: "Sync is unavailable: the local database could not be opened.", tone: "wait" },
};

/** Maps a refresh call result to one message. Never throws. */
export function refreshMessage(r: unknown): RefreshMessage {
  const ok = typeof r === "object" && r !== null && "ok" in r ? (r as { ok: unknown }).ok : undefined;
  if (typeof ok === "string" && Object.hasOwn(MESSAGES, ok)) {
    const o = ok as TriggerOutcome;
    return { outcome: o, ...MESSAGES[o], isError: false };
  }
  return { outcome: "Failed", text: "Refresh failed (Unknown).", tone: "fail", isError: true };
}
