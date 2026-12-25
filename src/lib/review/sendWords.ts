// Why an answer to a thread or resolving it (U68), a general comment or asking
// a reviewer again (U80) did not reach GitHub.
import type { SubmitError } from "../bindings";

const WHY: Partial<Record<SubmitError | "Unknown", string>> = {
  NotSent: "GitHub could not be reached. Nothing was sent.",
  GhMissing: "The gh command was not found. Nothing was sent.",
  NotAllowed: "gh is not signed in for this repo, or your account may not do this here.",
  WrongAccount: "gh is signed in as another account than this repo uses. Nothing was sent.",
  PendingThere: "You have a review on GitHub that is not submitted. Submit or discard it there first.",
  Refused: "GitHub refused it. The thread may be gone.",
  Unsure: "The connection broke while sending. Look on GitHub before you try again: it may be there.",
  Busy: "Something else is being sent. Try again in a moment.",
  Empty: "Write something first.",
  Local: "This thread is no longer stored. Sync and try again.",
};
const OTHER = "Something went wrong. Look on GitHub before you try again.";
const GONE = "This pull request is no longer stored. Sync and try again.";
export const threadWhy = (e: SubmitError | "Unknown") => WHY[e] ?? OTHER;
export const commentWhy = (e: SubmitError | "Unknown") =>
  ({ Refused: "GitHub refused it. The conversation may be locked.", Local: GONE } as typeof WHY)[e] ?? threadWhy(e);
export const askWhy = (e: SubmitError | "Unknown") =>
  ({ Refused: "GitHub refused it. They may no longer have access to this repo.", Local: GONE } as typeof WHY)[e] ?? threadWhy(e);
