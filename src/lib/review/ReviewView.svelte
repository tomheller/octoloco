<script lang="ts">
  // The review view (U58 to U65): a PR's changes over the whole window, read
  // from the local clone. The tree on the left, one file at a time in the
  // middle. Viewed files, comments and the summary stay on this machine until
  // Finish review sends them (R5).
  import { onMount, tick, untrack } from "svelte";
  import type { Api } from "../api";
  import type { Anchor, CiNote, DiffChange, FileDiff, FixError, LineSpot, MovedBlock, ReviewData_Serialize, ReviewDraft_Serialize, ReviewError, ReviewFile, ReviewThread_Serialize, StackPr, SubmitError } from "../bindings";
  import { openOverlay } from "../keyboard/overlayFocus";
  import { MESSAGES, httpsMightHelp, isFailure, type CloneFailure } from "../repos/failures";
  import Icon from "../shell/Icon.svelte";
  import { isBlank } from "../ui/markdown";
  import Kbd from "../ui/Kbd.svelte";
  import About from "./About.svelte";
  import { newest } from "./fresh";
  import CiCard from "./CiCard.svelte";
  import Composer from "./Composer.svelte";
  import FinishPanel, { type Choice } from "./FinishPanel.svelte";
  import Feedback from "./Feedback.svelte";
  import FindPanel from "./FindPanel.svelte";
  import ImageDiff from "./ImageDiff.svelte";
  import Note from "./Note.svelte";
  import TextDiff from "./TextDiff.svelte";
  import { areaOf, linesOf, placeName, sameSpot } from "./anchor";
  import { lines } from "./diff";
  import { targetOf } from "./suggest";
  import { feedbackOrder, settled } from "./feedback";
  import { fixWhy } from "./fixWords";
  import { isStaged, stagedChanges, withStaged } from "./staged.svelte";
  import { commentWhy, threadWhy } from "./sendWords";
  import { IMAGE_MODES, loadPrefs, savePrefs, type ReviewPrefs } from "./prefs";
  import { groupKey, readingOrder, readingRows, treeOrder, treeRows } from "./tree";
  import { movesIn } from "./moves";
  import type { SessionState } from "../inbox/sessionState";
  import { fmtClock } from "../inbox/sessionTime";

  let {
    api,
    pr,
    session = null,
    said = null,
    onsent,
    onpr,
    onclose,
  }: {
    api: Pick<Api, "openReview" | "prStack" | "fullThreads" | "applySuggestion" | "openInEditor" | "setThreadDone" | "openWorktree" | "findInRepo" | "repoFile" | "ciNotes" | "movedCode" | "reviewFile" | "reviewImage" | "setFileViewed" | "setReviewed" | "cloneRepo" | "cancelCloneRepo" | "commentHunks" | "addReviewDraft" | "updateReviewDraft" | "deleteReviewDraft" | "stagedNews" | "setReviewSummary" | "submitReview" | "setDraftPrivate" | "sendReply" | "sendComment" | "markTalkSeen" | "resolveThread" | "refresh" | "onSyncDone">;
    pr: { node_id: string; repo_id: number; repo_full_name: string; number: number; title: string };
    /** The review session this PR is in (U67). */
    session?: SessionState | null;
    /** What was sent for the PR before this one. */
    said?: string | null;
    /** A review was sent; the words name what and where. */
    onsent?: (what: string | null) => void;
    /** Opens another PR of the same stack here (U76). */
    onpr?: (pr: StackPr) => void;
    onclose: () => void;
  } = $props();

  const PROBLEMS: Record<ReviewError | "Unknown", string> = {
    UnknownPr: "This pull request is no longer stored. Sync and try again.",
    NotCloned: "",
    GitMissing: "git is not installed.",
    Fetch: "The pull request could not be fetched into your clone. Check the connection and that git can reach the repo, then try again.",
    NoBase: "The base branch is unknown, or it shares no history with this pull request in your clone.",
    Git: "git could not read the changes from your clone.",
    Invalid: "The changes could not be read.",
    Database: "The local database could not be read.",
    Unknown: "The changes could not be read.",
  };

  let data = $state<ReviewData_Serialize | null>(null);
  let problem = $state<ReviewError | "Unknown" | null>(null);
  let prefs = $state<ReviewPrefs>(loadPrefs());
  let scope = $state<"all" | "since">("all");
  let filter = $state("");
  let closed = $state.raw<ReadonlySet<string>>(new Set([groupKey("generated")]));
  let path = $state<string | null>(null);
  /** The current file was entered backwards, so it starts at its last change. */
  let fromEnd = $state(false);
  let saveFailed = $state(false);
  /** Marked reviewed in this window; Undo puts the earlier mark back. */
  let marked = $state(false);
  let alive = true;

  const since = $derived(data?.since ?? null);
  const reading = $derived(prefs.order === "reading");
  const files = $derived.by<ReviewFile[]>(() => {
    const list = (scope === "since" ? since?.files : data?.files) ?? [];
    return reading ? readingOrder(list) : treeOrder(list);
  });
  const matching = $derived(filter.trim() ? files.filter((f) => f.path.toLowerCase().includes(filter.trim().toLowerCase())) : files);
  const file = $derived(files.find((f) => f.path === path) ?? null);
  /** A filter opens all; the group being read is never folded away. */
  const shut = $derived(filter.trim() ? new Set<string>() : reading && file ? new Set([...closed].filter((c) => c !== groupKey(file.kind))) : closed);
  const rows = $derived(reading ? readingRows(matching, shut) : treeRows(matching, shut));
  const seen = $derived(files.filter((f) => f.viewed).length);
  const day = (iso: string) => new Date(iso).toLocaleDateString([], { day: "numeric", month: "short" });

  /** The blocks the PR only moved (U72). */
  let moved = $state.raw<MovedBlock[]>([]);
  /** What failing checks say about this version (U73). */
  let ci = $state.raw<CiNote[]>([]);
  const ciIn = (p: string) => ci.filter((c) => c.path === p);
  const ciEnd = (c: CiNote): LineSpot => ({ old: false, line: c.end });
  /** First those in the PR's files, in the order of the list. */
  const ciHere = $derived(files.flatMap((f) => ciIn(f.path)));
  const ciElsewhere = $derived(ci.filter((c) => !data?.files.some((f) => f.path === c.path)));
  let ciAt = $state(-1);
  function nextCi() {
    if (!ciHere.length) return;
    ciAt = (ciAt + 1) % ciHere.length;
    const c = ciHere[ciAt];
    goToLine({ path: c.path, spot: ciEnd(c) });
  }

  async function load() {
    data = null;
    moved = [];
    ci = [];
    ciAt = -1;
    stagedLater = false;
    problem = null;
    const r = await api.openReview(pr.node_id);
    if (!alive) return;
    if (!("ok" in r)) {
      problem = r.error;
      return;
    }
    data = r.ok;
    summary = r.ok.summary;
    pane = r.ok.own && r.ok.threads.some((t) => !settled(t)) ? "feedback" : "files";
    void loadWhole();
    void api.ciNotes(pr.node_id).then((c) => {
      // Their lines are those of one commit only.
      if (alive && "ok" in c && c.ok && data?.head === r.ok.head && c.ok.head === r.ok.head) ci = c.ok.notes;
    });
    void api.movedCode(pr.node_id).then((m) => {
      if (alive && "ok" in m && data?.head === r.ok.head) moved = m.ok;
    });
    // Coming back to a PR: what is new since then is what there is to read.
    setScope(r.ok.since?.files?.length ? "since" : "all");
    // Before anything was read, what the PR is for comes first (U79).
    if (!r.ok.own && !r.ok.since && !isBlank(r.ok.body) && !r.ok.files.some((f) => f.viewed)) showAbout();
  }
  function setScope(s: "all" | "since") {
    scope = s;
    if (!file) go(files.find((f) => !f.viewed) ?? files[0] ?? null);
  }

  // Cloning, for a repo without a local clone.
  let cloning = $state(false);
  let cloneError = $state<CloneFailure | null>(null);
  async function clone(ssh: boolean) {
    if (cloning) return;
    cloning = true;
    cloneError = null;
    const r = await api.cloneRepo(pr.repo_id, ssh);
    if (!alive) return;
    cloning = false;
    if ("ok" in r) await load();
    else if (r.error !== "Cancelled") cloneError = r.error;
  }

  // The current file's text. Images load on their own.
  let asText = $state(false);
  const isImage = $derived(!!file && file.image && !asText);
  /** An SVG is both a picture and text. */
  const both = $derived(!!file && file.image && !file.binary);
  type Shown = { key: string; diff: FileDiff } | { key: string; error: string };
  let shown = $state.raw<Shown | null>(null);
  const cache = new Map<string, FileDiff>();
  const keyOf = (f: ReviewFile, ws: boolean) => `${f.old_blob}:${f.new_blob}:${ws}`;
  const wantsText = (f: ReviewFile) => !f.submodule && !f.binary && f.old_blob !== f.new_blob;
  async function read(f: ReviewFile, ws: boolean): Promise<Shown> {
    const key = keyOf(f, ws);
    const hit = cache.get(key);
    if (hit) return { key, diff: hit };
    const r = await api.reviewFile(pr.node_id, f.old_blob ?? null, f.new_blob ?? null, ws);
    if (!("ok" in r)) return { key, error: PROBLEMS[r.error] || PROBLEMS.Unknown };
    cache.set(key, r.ok);
    return { key, diff: r.ok };
  }
  const want = $derived(file && !isImage && wantsText(file) ? keyOf(file, prefs.hideWhitespace) : null);
  $effect(() => {
    const f = file;
    if (!want || !f) return;
    const ws = prefs.hideWhitespace;
    const next = files[files.indexOf(f) + 1];
    void read(f, ws).then((s) => {
      if (!alive || want !== s.key) return;
      shown = s;
      // The next file is most likely wanted next.
      if (next && !next.image && wantsText(next)) void read(next, ws);
    });
  });
  const current = $derived(shown && shown.key === want ? shown : null);

  // Comments (U62, U64, U65): mine that wait, and the threads on GitHub.
  type Item = { key: string; anchor: Anchor; draft: ReviewDraft_Serialize | null; thread: ReviewThread_Serialize | null };
  const mine = (d: ReviewDraft_Serialize): Item => ({ key: `d${d.id}`, anchor: d.anchor, draft: d, thread: null });
  const items = $derived<Item[]>([
    ...(data?.threads ?? []).filter((t) => t.path === path).map((t) => ({ key: `t${t.id}`, anchor: t.anchor, draft: null, thread: t })),
    ...(data?.drafts ?? []).filter((d) => d.path === path && !threadOf(d)).map(mine),
  ]);
  /** The thread a waiting answer is shown under (U68). */
  const threadOf = (d: ReviewDraft_Serialize) => (d.reply_to ? (data?.threads.find((t) => t.id === d.reply_to) ?? null) : null);
  /** What a review sends: all that waits but my private notes (U70) and what I have not checked (U82). */
  const outgoing = $derived((data?.drafts ?? []).filter((d) => !d.private && !isStaged(d)));
  /** What an assistant staged, in the order of the files. */
  const unchecked = $derived((data?.files.length ? (reading ? readingOrder(data.files) : treeOrder(data.files)) : []).flatMap((f) => (data?.drafts ?? []).filter((d) => isStaged(d) && d.path === f.path)));
  let uncheckedAt: number | null = null;
  function nextUnchecked() {
    const next = unchecked[(unchecked.findIndex((d) => d.id === uncheckedAt) + 1) % unchecked.length];
    if (!next) return;
    uncheckedAt = next.id;
    show(next);
  }
  /** It staged comments on commits that came after what is shown here. */
  let stagedLater = $state(false);
  async function lookForStaged() {
    if (!data || document.hidden || sending || saves.size) return;
    const [before, n] = [data, saved];
    const r = await api.stagedNews(pr.node_id, data.head, data.drafts.filter(isStaged).map((d) => d.id).sort((a, b) => a - b));
    // Something of mine changed meanwhile: the next look tells.
    if (!alive || data !== before || saved !== n || saves.size || !("ok" in r)) return;
    stagedLater = r.ok === "Moved";
    if (typeof r.ok === "object") data.drafts = withStaged(data.drafts, r.ok.Now, editing);
  }
  const count = (p: string) => (data?.drafts ?? []).filter((d) => d.path === p).length + (data?.threads ?? []).filter((t) => t.path === p && !t.resolved).length;
  /** The file in the whole PR: comments are about that, in every scope. */
  const whole = $derived(data?.files.find((f) => f.path === path) ?? null);
  /** Since my review, the old side is not the PR's, so its lines have no place here. */
  const oldSide = $derived(scope === "all");
  const asLines = $derived(!!current && "diff" in current && typeof current.diff === "object");
  const newText = $derived(current && "diff" in current && typeof current.diff === "object" ? current.diff.Text.new : null);
  const inline = (i: Item) => {
    const l = linesOf(i.anchor);
    return !!l && asLines && i.draft?.placed !== false && (oldSide || (!l.start.old && !l.end.old));
  };
  const onImage = (i: Item) => !!areaOf(i.anchor) && isImage && i.draft?.placed !== false;
  const areas = $derived(items.filter(onImage));
  /** While the file is read nothing is listed that belongs to a line in it. */
  const onFile = $derived(items.filter((i) => !inline(i) && !onImage(i) && !(want && !current && linesOf(i.anchor) && i.draft?.placed !== false)));

  let composing = $state.raw<{ file: Pick<ReviewFile, "path" | "old_blob" | "new_blob">; anchor: Anchor; reply?: string; text?: string } | null>(null);
  let editing = $state<number | null>(null);
  let drawing = $state(false);
  const writingOnFile = $derived(composing?.anchor === "File" && !composing.reply);
  /** Not one I just sent, whose id on GitHub is not known yet. */
  const onGitHub = (t: ReviewThread_Serialize) => !t.id.startsWith("sent-");
  const composingLines = $derived(composing ? linesOf(composing.anchor) : null);
  const composingArea = $derived(composing ? areaOf(composing.anchor) : null);
  /** A message on a line the file does not have is shown above it. */
  const ciInline = (c: CiNote) => asLines && newText !== null && c.end <= newLength;
  const newLength = $derived(newText === null ? 0 : lines(newText).length);
  const ciFile = $derived(file && !isImage && !(want && !current) ? ciIn(file.path) : []);
  const spots = $derived([...ciFile.filter(ciInline).map(ciEnd), ...items.filter(inline).map((i) => linesOf(i.anchor)!.end), ...(composingLines ? [composingLines.end] : [])]);
  const marks = $derived([
    ...areas.map((i, n) => ({ key: i.key, n: n + 1, area: areaOf(i.anchor)! })),
    ...(composingArea ? [{ key: "new", n: null, area: composingArea }] : []),
  ]);

  let hunks = $state.raw<{ key: string; list: DiffChange[] } | null>(null);
  const hunkCache = new Map<string, DiffChange[]>();
  const hunkKey = $derived(whole && asLines ? `${whole.old_blob}:${whole.new_blob}` : null);
  $effect(() => {
    const [k, f] = [hunkKey, whole];
    if (!k || !f) return;
    const hit = hunkCache.get(k);
    if (hit) {
      hunks = { key: k, list: hit };
      return;
    }
    void api.commentHunks(pr.node_id, f.old_blob ?? null, f.new_blob ?? null).then((r) => {
      if (!alive || !("ok" in r)) return;
      hunkCache.set(k, r.ok);
      if (hunkKey === k) hunks = { key: k, list: r.ok };
    });
  });

  function compose(anchor: Anchor) {
    if (!whole) return;
    editing = null;
    drawing = false;
    composing = { file: whole, anchor };
  }
  function answer(t: ReviewThread_Serialize) {
    const at = file ?? { path: t.path, old_blob: null, new_blob: null };
    editing = null;
    drawing = false;
    composing = { file: at, anchor: "File", reply: t.id };
  }
  let problems = $state<Record<string, string | null>>({});
  async function sendNow(t: ReviewThread_Serialize, body: string): Promise<string | null> {
    const c = composing;
    const r = await saving(api.sendReply(pr.node_id, t.id, body));
    if (!("ok" in r)) return threadWhy(r.error);
    t.notes.push({ author: "You", body: body.trimEnd(), at: new Date().toISOString(), url: null, whole: true, apply: null });
    if (composing === c) composing = null;
    void api.refresh();
    return null;
  }
  /** A general comment, sent at once (U80). */
  async function comment(body: string): Promise<string | null> {
    const r = await saving(api.sendComment(pr.node_id, body));
    if (!("ok" in r)) return commentWhy(r.error);
    data?.talk.said.push({ id: `sent-${data.talk.said.length}`, author_login: "You", body: body.trim(), cut: false, at: new Date().toISOString(), review: null, url: null, fresh: false });
    void api.refresh();
    return null;
  }
  async function resolve(t: ReviewThread_Serialize, on: boolean) {
    const r = await api.resolveThread(pr.node_id, t.id, on);
    problems[t.id] = "ok" in r ? null : threadWhy(r.error);
    if (!("ok" in r)) return;
    t.resolved = on;
    void api.refresh();
  }
  async function setPrivate(d: ReviewDraft_Serialize, on: boolean) {
    const r = await saving(api.setDraftPrivate(pr.node_id, d.id, on));
    saveFailed = !("ok" in r);
    if (!saveFailed) checked(Object.assign(d, { private: on }));
  }
  /** Saves under way: a review is sent only when they are done. */
  const saves = new Set<Promise<unknown>>();
  let saved = 0;
  async function saving<T>(p: Promise<T>): Promise<T> {
    saves.add(p);
    try {
      return await p;
    } finally {
      saves.delete(p);
      saved++;
    }
  }
  const adder = (c: NonNullable<typeof composing>, asNote = false) => async (text: string) => {
    const { file: f, anchor } = c;
    const r = await saving(api.addReviewDraft(pr.node_id, { path: f.path, old_blob: f.old_blob ?? null, new_blob: f.new_blob ?? null, anchor, body: text, reply_to: c.reply ?? null, private: asNote }));
    const ok = "ok" in r;
    if (ok) data?.drafts.push(r.ok);
    if (ok && composing === c) composing = null;
    // Closed while saving and not kept: back it comes, words and all.
    if (!ok && composing === null && alive && path === f.path) composing = { ...c, text };
    saveFailed = !ok;
    return ok;
  };
  const editor = (d: ReviewDraft_Serialize) => async (text: string) => {
    const r = await saving(api.updateReviewDraft(pr.node_id, d.id, text, false));
    const ok = "ok" in r;
    const now = data?.drafts.find((x) => x.id === d.id);
    if (ok && now) checked(Object.assign(now, { body: text.trimEnd() }));
    if (ok && editing === d.id) editing = null;
    saveFailed = !ok;
    return ok;
  };
  /** I looked at what an assistant staged, so it is mine now (U82). */
  function checked(d: ReviewDraft_Serialize) {
    if (!isStaged(d)) return;
    d.staged_by = null;
    stagedChanges.n++;
  }
  async function putOnFile(d: ReviewDraft_Serialize) {
    const r = await saving(api.updateReviewDraft(pr.node_id, d.id, d.body, true));
    saveFailed = !("ok" in r);
    if (!saveFailed) Object.assign(d, { anchor: "File", placed: true, reply_to: null });
  }
  async function drop(d: ReviewDraft_Serialize) {
    const r = await saving(api.deleteReviewDraft(pr.node_id, d.id));
    saveFailed = !("ok" in r);
    if (!saveFailed && data) data.drafts = data.drafts.filter((x) => x.id !== d.id);
    if (!saveFailed && isStaged(d)) stagedChanges.n++;
  }

  // Finish review (U63).
  let finishButton: HTMLElement | undefined = $state();
  let finishing = $state(false);
  let choice = $state<Choice>("Comment");
  let summary = $state("");
  let sending = $state(false);
  let submitError = $state<SubmitError | "Unknown" | null>(null);
  let sent = $state<string | null>(null);
  let summaryTimer: ReturnType<typeof setTimeout> | undefined;
  function saveSummary() {
    if (summaryTimer === undefined) return;
    clearTimeout(summaryTimer);
    summaryTimer = undefined;
    void saving(api.setReviewSummary(pr.node_id, summary)).then((r) => (saveFailed = !("ok" in r)));
  }
  function summaryTyped() {
    clearTimeout(summaryTimer);
    summaryTimer = setTimeout(saveSummary, 400);
  }
  function openFinish() {
    // A comment still being written is kept, so it is in the review.
    composing = null;
    editing = null;
    drawing = false;
    submitError = null;
    finishing = true;
  }
  function closeFinish() {
    saveSummary();
    finishing = false;
  }
  const STATE: Record<string, string> = { Comment: "COMMENTED", Approve: "APPROVED", RequestChanges: "CHANGES_REQUESTED" };
  const SENT: Record<string, string> = { Comment: "Comments sent", Approve: "Approved", RequestChanges: "Changes requested" };
  async function submit(anyway: boolean) {
    if (!data || sending) return;
    if (choice === "Mark") {
      closeFinish();
      await mark(true);
      return;
    }
    sending = true;
    submitError = null;
    // Written once more on purpose: it tells whether saving works now.
    clearTimeout(summaryTimer);
    summaryTimer = undefined;
    await Promise.allSettled([...saves]);
    saveFailed = !("ok" in (await api.setReviewSummary(pr.node_id, summary)));
    if (saveFailed || composing) {
      submitError = "Local";
      sending = false;
      return;
    }
    const verdict = choice;
    const r = await api.submitReview(pr.node_id, data.head, verdict, anyway);
    sending = false;
    if (!alive) return void ("ok" in r && api.refresh());
    if (!("ok" in r)) {
      submitError = r.error;
      return;
    }
    // Shown as sent until the sync brings them back as GitHub has them.
    const before = data.threads.length;
    for (const d of outgoing) {
      const said = { author: "You", body: d.body, at: new Date().toISOString(), url: null, whole: true, apply: null };
      const t = threadOf(d);
      if (t) t.notes.push(said);
      else data.threads.push({ id: `sent-${d.id}`, path: d.path, anchor: d.anchor, resolved: false, outdated: false, done: false, fresh: 0, notes: [said] });
    }
    if (data.threads.length > before) unsynced = before;
    data.drafts = data.drafts.filter((d) => d.private || isStaged(d));
    if (summary.trim())
      data.talk.said.push({ id: `sent-${data.talk.said.length}`, author_login: "You", body: summary.trim(), cut: false, at: new Date().toISOString(), review: STATE[verdict], url: null, fresh: false });
    summary = "";
    choice = "Comment";
    finishing = false;
    sent = SENT[verdict];
    onsent?.(`${sent}: ${pr.repo_full_name}#${pr.number}`);
    void api.refresh();
    if (session) await moveOn("done");
  }
  /** On to the session's next PR (U67); what was typed here is kept. */
  let moving = $state(false);
  async function moveOn(m: "done" | "skipped") {
    if (!session || moving || sending) return;
    moving = true;
    saveFailed = !(await session.next(m));
    moving = false;
  }
  /** How many threads there were before the comments just sent; null when none are awaited. */
  let unsynced: number | null = null;
  async function synced() {
    if (unsynced === null) return;
    const again = await api.openReview(pr.node_id);
    if (!alive || unsynced === null || !data || !("ok" in again) || again.ok.head !== data.head || again.ok.threads.length <= unsynced) return;
    unsynced = null;
    data.threads = again.ok.threads;
    void loadWhole();
  }
  async function reload() {
    closeFinish();
    await Promise.allSettled([...saves]);
    submitError = null;
    if (!alive) return;
    unsynced = null;
    path = null;
    await load();
  }

  /** The comment to bring into view once its file is there. */
  let target = $state<Item["key"] | null>(null);
  function show(d: ReviewDraft_Serialize) {
    closeFinish();
    if (!files.some((f) => f.path === d.path)) scope = "all";
    const f = files.find((x) => x.path === d.path);
    if (!f) return;
    go(f);
    target = `d${d.id}`;
  }
  function pick(key: string) {
    target = key;
  }
  $effect(() => {
    const k = target;
    if (!k || (want && !current)) return;
    const d = data?.drafts.find((x) => `d${x.id}` === k);
    const i = items.find((x) => x.key === k) ?? items.find((x) => d && x.thread && x.thread === threadOf(d));
    void (async () => {
      const l = i && inline(i) ? linesOf(i.anchor) : null;
      await tick();
      if (l) await text?.reveal(l.end);
      dialog?.querySelector(`[data-note="${k}"]`)?.scrollIntoView?.({ block: "center" });
      if (target === k) target = null;
    })();
  });

  /** A line to bring into view once its file is there. */
  let jump = $state.raw<{ path: string; spot: LineSpot } | null>(null);
  function goToLine(to: { path: string; spot: LineSpot }) {
    if (!files.some((f) => f.path === to.path)) scope = "all";
    const f = files.find((x) => x.path === to.path);
    if (!f) return;
    go(f);
    if (f.image && !f.binary) asText = true;
    jump = to;
  }
  $effect(() => {
    const j = jump;
    if (!j || path !== j.path || !current) return;
    void tick().then(async () => {
      await text?.reveal(j.spot);
      if (jump === j) jump = null;
    });
  });

  // The PRs this one builds on, and those that build on it (U76). In a
  // session the queue says what comes next, so it is left out.
  let stack = $state.raw<StackPr[]>([]);
  const stackAt = $derived(stack.findIndex((p) => p.node_id === pr.node_id));
  const above = $derived(stackAt < 0 ? null : (stack[stackAt + 1] ?? null));
  function toPr(p: StackPr | null | undefined) {
    if (!p || p.node_id === pr.node_id || sending) return;
    onsent?.(null);
    onpr?.(p);
  }

  // Working through the feedback on my own PR (U75).
  let pane = $state<"files" | "feedback">("files");
  const own = $derived(data?.own ?? false);
  const feedback = $derived(feedbackOrder(data?.threads ?? [], files.map((f) => f.path)));
  let feedbackId = $state<string | null>(null);
  /** A thread on a file that is not in the list, shown by itself. */
  const loose = $derived(!file && pane === "feedback" ? (feedback.find((t) => t.id === feedbackId) ?? null) : null);
  /** The sync keeps only the start of each comment: here is the rest. */
  async function loadWhole() {
    if (!data?.threads.length) return;
    const r = await api.fullThreads(pr.node_id);
    if (!alive || !data || !("ok" in r)) return;
    for (const t of data.threads) {
      const full = r.ok.find((f) => f.id === t.id);
      // Fewer than here: it was asked before my own answer was in.
      if (full && full.notes.length >= t.notes.length) t.notes = full.notes;
    }
  }
  function pickFeedback(t: ReviewThread_Serialize) {
    feedbackId = t.id;
    if (!files.some((f) => f.path === t.path)) scope = "all";
    go(files.find((f) => f.path === t.path) ?? null);
    target = `t${t.id}`;
  }
  function stepFeedback(delta: 1 | -1) {
    const open = feedback.filter((t) => !settled(t));
    const i = open.findIndex((t) => t.id === feedbackId);
    const next = open[i < 0 ? 0 : i + delta];
    if (next) pickFeedback(next);
  }
  async function setDone(t: ReviewThread_Serialize, on: boolean) {
    t.done = on;
    const r = await saving(api.setThreadDone(pr.node_id, t.id, on));
    saveFailed = !("ok" in r);
    if (saveFailed) t.done = !on;
  }
  let fixed = $state<Record<string, string | null>>({});
  let offers = $state.raw<Record<string, { label: string; run: () => void } | null>>({});
  async function fix(t: ReviewThread_Serialize, step: () => Promise<FixError | "Unknown" | null>) {
    problems[t.id] = fixed[t.id] = null;
    offers = { ...offers, [t.id]: null };
    const e = await step();
    if (e === null) return;
    problems[t.id] = fixWhy(e);
    if (e === "NoWorktree") offers = { ...offers, [t.id]: { label: "Open a worktree", run: () => void withWorktree(t, step) } };
  }
  async function withWorktree(t: ReviewThread_Serialize, step: () => Promise<FixError | "Unknown" | null>) {
    offers = { ...offers, [t.id]: null };
    problems[t.id] = null;
    fixed[t.id] = "Opening a worktree…";
    const r = await api.openWorktree(pr.node_id);
    fixed[t.id] = null;
    if ("ok" in r) await fix(t, step);
    else problems[t.id] = "The worktree could not be opened. Try it from the inbox, which says why.";
  }
  const applyIn = (t: ReviewThread_Serialize, comment: string) =>
    fix(t, async () => {
      const r = await api.applySuggestion(pr.node_id, comment);
      if (!("ok" in r)) return r.error;
      fixed[t.id] = `Changed line ${r.ok.line} of ${r.ok.path} in your worktree. Commit and push it yourself.`;
      void setDone(t, true);
      return null;
    });
  const editIn = (t: ReviewThread_Serialize) =>
    fix(t, async () => {
      const r = await api.openInEditor(pr.node_id, t.path, linesOf(t.anchor)?.start.line ?? 1);
      return "ok" in r ? null : r.error;
    });

  // Looking beyond the diff (U74).
  let find = $state.raw<{ text: string; word: boolean } | null>(null);
  function openFind(text = window.getSelection()?.toString().trim() ?? "", word = /^[\p{L}\p{N}_$]+$/u.test(text)) {
    find = { text: text.includes("\n") ? "" : text, word };
  }

  let body: HTMLElement | undefined = $state();
  let text: TextDiff | undefined = $state();
  /** The description and the conversation are shown instead of a file. */
  let about = $state(false);
  let before: string | null = null;
  function showAbout() {
    const was = path;
    go(null);
    before = was;
    about = true;
  }
  const talkNew = $derived(data?.talk.said.filter((s) => s.fresh).length ?? 0);
  function seenTalk(at: string) {
    for (const s of data?.talk.said ?? []) s.fresh = false;
    void api.markTalkSeen(pr.node_id, null, at);
  }
  /** Threads that had something new when their file was opened (U81). */
  let news = $state.raw<ReadonlySet<string>>(new Set());
  $effect(() => {
    const fresh = (data?.threads ?? []).filter((t) => t.fresh && (t.path === file?.path || t.id === loose?.id));
    if (!fresh.length) return;
    untrack(() => {
      news = new Set([...news, ...fresh.map((t) => t.id)]);
      for (const t of fresh) {
        const at = newest(t.notes.map((n) => n.at));
        t.fresh = 0;
        if (at) void api.markTalkSeen(pr.node_id, t.id, at);
      }
    });
  });
  const newIn = (p: string) => (data?.threads ?? []).some((t) => t.path === p && t.fresh);
  function toggleAbout() {
    if (about) go(files.find((f) => f.path === before) ?? files[0] ?? null);
    else showAbout();
  }
  function go(f: ReviewFile | null, end = false) {
    about = false;
    if (f?.path === path) return;
    path = f?.path ?? null;
    fromEnd = end;
    asText = false;
    composing = null;
    editing = null;
    drawing = false;
    body?.scrollTo?.({ top: 0 });
  }
  function stepFile(delta: 1 | -1, end = false) {
    const list = matching.length ? matching : files;
    const i = list.findIndex((f) => f.path === path);
    const f = list[i + delta];
    if (f && (i >= 0 || delta === 1)) go(f, end);
  }
  function stepChange(delta: 1 | -1) {
    // A file still being read has changes to come; do not skip it.
    if (want && !current) return;
    if (!text?.step(delta)) stepFile(delta, delta === -1);
  }

  const version = (f: ReviewFile) => f.new_blob ?? f.old_blob ?? null;
  function setViewed(p: string, blob: string, on: boolean) {
    for (const f of [...(data?.files ?? []), ...(data?.since?.files ?? [])])
      if (f.path === p) f.viewed = on && version(f) === blob;
  }
  async function toggleViewed(f: ReviewFile, advance: boolean) {
    const blob = version(f);
    if (!blob) return;
    const on = !f.viewed;
    const p = f.path;
    setViewed(p, blob, on);
    if (on && advance) {
      const i = files.findIndex((x) => x.path === p);
      const next = [...files.slice(i + 1), ...files.slice(0, i)].find((x) => !x.viewed);
      if (next) go(next);
    }
    const r = await api.setFileViewed(pr.node_id, p, on ? blob : null);
    saveFailed = !("ok" in r);
    if (saveFailed) setViewed(p, blob, !on);
  }
  async function mark(on: boolean) {
    if (!data) return;
    const m = on ? { head: data.head, at: new Date().toISOString().replace(/\.\d+Z$/, "Z") } : data.mark;
    const r = await api.setReviewed(pr.node_id, m);
    saveFailed = !("ok" in r);
    if (!saveFailed) marked = on;
  }

  function setPrefs(p: Partial<ReviewPrefs>) {
    prefs = { ...prefs, ...p };
    savePrefs(prefs);
  }
  function toggleDir(p: string) {
    const next = new Set(closed);
    if (!next.delete(p)) next.add(p);
    closed = next;
  }

  function onkey(e: KeyboardEvent) {
    if (e.ctrlKey || e.metaKey || e.altKey || e.isComposing || e.defaultPrevented || !data || finishing) return;
    if (e.target instanceof Element && e.target.closest(".find")) return;
    if (e.target instanceof HTMLTextAreaElement || (e.target instanceof HTMLInputElement && !/^(checkbox|radio|range)$/.test(e.target.type))) return;
    const act: Record<string, () => void> = {
      j: () => (pane === "feedback" ? stepFeedback(1) : stepFile(1)),
      k: () => (pane === "feedback" ? stepFeedback(-1) : stepFile(-1)),
      t: () => { if (own) pane = pane === "files" ? "feedback" : "files"; },
      n: () => stepChange(1),
      p: () => stepChange(-1),
      v: () => { if (file && !e.repeat) void toggleViewed(file, true); },
      u: () => setPrefs({ mode: prefs.mode === "split" ? "unified" : "split" }),
      h: () => setPrefs({ hideWhitespace: !prefs.hideWhitespace }),
      x: () => text?.toggleAll(),
      e: nextCi,
      i: nextUnchecked,
      "]": () => toPr(above),
      "[": () => { if (stackAt > 0) toPr(stack[stackAt - 1]); },
      a: toggleAbout,
      g: () => openFind(),
      o: () => setPrefs({ order: reading ? "folders" : "reading" }),
      c: () => { if (isImage) drawing = !!whole && !drawing; else text?.pickChange(); },
      f: () => compose("File"),
      r: openFinish,
      s: () => { if (since?.files) setScope(scope === "since" ? "all" : "since"); },
    };
    const image = isImage ? IMAGE_MODES[Number(e.key) - 1] : undefined;
    const f = image ? () => setPrefs({ image }) : act[e.key];
    if (!f) return;
    e.preventDefault();
    f();
  }

  let dialog: HTMLElement | undefined = $state();
  onMount(() => {
    let unlisten: (() => void) | undefined;
    void api.onSyncDone(() => void synced()).then((u) => (alive ? (unlisten = u) : u())).catch(() => {});
    void load();
    // Another process stages them, so there is nothing that would tell.
    const looking = setInterval(() => void lookForStaged(), 4000);
    if (!session && onpr)
      void api.prStack(pr.node_id).then((s) => {
        if (alive && "ok" in s) stack = s.ok;
      });
    const release = dialog ? openOverlay(dialog, () => (drawing ? (drawing = false) : find ? (find = null) : onclose())) : () => {};
    // Tab stays in this window: what is behind it cannot be seen.
    const keepIn = (e: FocusEvent) => {
      if (dialog && e.target instanceof Node && !dialog.contains(e.target)) dialog.focus();
    };
    document.addEventListener("focusin", keepIn);
    return () => {
      saveSummary();
      clearInterval(looking);
      alive = false;
      unlisten?.();
      document.removeEventListener("focusin", keepIn);
      release();
      // A running clone goes on: closing is not cancelling.
    };
  });
  // The tree follows the keys.
  $effect(() => {
    if (path) dialog?.querySelector('.tree [aria-current="true"]')?.scrollIntoView?.({ block: "nearest" });
  });

  const WORD: Record<string, string> = { added: "Added", removed: "Removed", renamed: "Renamed" };
</script>

<svelte:window onkeydown={onkey} />

{#snippet note(i: Item, n: number | null)}
  <div data-note={i.key}>
    <Note draft={i.draft} thread={i.thread} fresh={!!i.thread && news.has(i.thread.id)} {n} target={inline(i) ? targetOf(i.anchor, newText) : null} editing={!!i.draft && editing === i.draft.id}
      onediting={(on) => { composing = null; editing = on && i.draft ? i.draft.id : null; }}
      onedit={i.draft ? editor(i.draft) : undefined}
      ondelete={() => { if (i.draft) void drop(i.draft); }}
      onfile={() => { if (i.draft) void putOnFile(i.draft); }}
      oncheck={() => { if (i.draft) void editor(i.draft)(i.draft.body); }}
      onprivate={(on) => { if (i.draft) void setPrivate(i.draft, on); }}
      onreply={i.thread && onGitHub(i.thread) ? () => answer(i.thread!) : undefined}
      onresolve={i.thread && onGitHub(i.thread) ? (on) => resolve(i.thread!, on) : undefined}
      unfold={!!i.thread && (composing?.reply === i.thread.id || !!data?.drafts.some((d) => d.reply_to === i.thread!.id))}
      onapply={own && i.thread ? (c) => void applyIn(i.thread!, c) : undefined}
      oneditor={own && i.thread ? () => void editIn(i.thread!) : undefined}
      offer={i.thread ? offers[i.thread.id] : null} done={i.thread ? fixed[i.thread.id] : null}
      problem={i.thread ? problems[i.thread.id] : null}>
      {#if i.thread}
        {#each (data?.drafts ?? []).filter((d) => d.reply_to === i.thread!.id) as d (d.id)}{@render note(mine(d), null)}{/each}
        {#if composing?.reply === i.thread.id}{@render writer()}{/if}
      {/if}
    </Note>
  </div>
{/snippet}
{#snippet writer()}
  {#if composing}
    {@const c = composing}
    {@const t = c.reply ? data?.threads.find((x) => x.id === c.reply) : null}
    {#key composing}
      <Composer place={c.reply ? "Your reply" : placeName(composing.anchor)} add={c.reply ? "Add to review" : "Add comment"}
        second={t ? { label: "Send now", title: "Posts it on GitHub at once, without a review", run: (b) => sendNow(t, b) }
          : { label: "Keep private", title: "Saves it as a note on this machine, never sent", run: async (b) => ((await adder(c, true)(b)) ? null : "That could not be saved. Try again.") }}
         target={composingLines ? targetOf(composing.anchor, newText) : undefined} text={composing.text ?? ""} unsaved={!!composing.text} onsave={adder(composing)} oncancel={() => (composing = null)} />
    {/key}
  {/if}
{/snippet}
{#snippet below(s: LineSpot)}
  {#each ciFile.filter((c) => ciInline(c) && sameSpot(ciEnd(c), s)) as c, i (i)}<CiCard note={c} place={c.start !== c.end} />{/each}
  {#each items.filter((i) => inline(i) && sameSpot(linesOf(i.anchor)!.end, s)) as i (i.key)}{@render note(i, null)}{/each}
  {#if composingLines && sameSpot(composingLines.end, s)}{@render writer()}{/if}
{/snippet}

<div class="review" role="dialog" aria-modal="true" aria-label="Review changes" tabindex="-1" bind:this={dialog} data-testid="review-view">
  <header>
    <div class="what">
      <span class="ref">{pr.repo_full_name}#{pr.number}</span>
      <h2>{pr.title}</h2>
    </div>
    {#if said && !sent}<span class="ok" role="status" data-testid="review-said"><Icon name="check" size={14} />{said}</span>{/if}
    {#if session}
      <span class="count session" data-testid="review-session" class:over={session.budget !== null && session.elapsed >= session.budget}>
        {session.at} of {session.total} · {fmtClock(session.elapsed)}{session.budget === null ? "" : ` of ${fmtClock(session.budget)}`}{session.paused ? " · paused" : ""}
      </span>
      <button type="button" class="btn sm" data-testid="session-skip" disabled={moving || sending} onclick={() => { onsent?.(null); void moveOn("skipped"); }}>Skip</button>
      <button type="button" class="btn sm" data-testid="session-done" disabled={moving || sending} title="Marks it done in the inbox without sending anything" onclick={() => { onsent?.(null); void moveOn("done"); }}>{session.at === session.total ? "Done, end session" : "Done, next PR"}</button>
    {/if}
    {#if data && files.length}
      <span class="count" data-testid="review-progress">{seen} of {files.length} viewed</span>
      <progress max={files.length} value={seen} aria-label="Files viewed"></progress>
    {/if}
    {#if data}
      {#if sent}
        <span class="ok" role="status" data-testid="review-sent"><Icon name="check" size={14} />{sent}</span>
      {:else if marked}
        <span class="ok" role="status" data-testid="review-marked"><Icon name="check" size={14} />Reviewed</span>
        <button type="button" class="btn sm" onclick={() => void mark(false)}>Undo</button>
      {/if}
      <button type="button" class="btn sm" class:primary={!composing && editing === null} data-testid="finish-open" aria-expanded={finishing} bind:this={finishButton} onclick={() => (finishing ? closeFinish() : openFinish())}>
        Finish review{#if outgoing.length}<span class="badge" title="Comments not sent yet">{outgoing.length}</span>{/if}
      </button>
    {/if}
    <button type="button" class="btn sm" aria-label="Close review" title="Close (Esc)" onclick={onclose}><Icon name="x" size={14} /></button>
  </header>

  {#if stack.length}
    <nav class="stack" aria-label="Stack" data-testid="stack">
      <span class="n">Stack</span>
      <ol>
        {#each stack as p, i (p.node_id)}
          <li>
            <button type="button" aria-current={p.node_id === pr.node_id ? "page" : undefined} title="{p.title}{p.reviewed ? " · you reviewed this version" : ""}" onclick={() => toPr(p)}>
              {#if p.reviewed || (p.node_id === pr.node_id && (sent || marked))}<span class="ok"><Icon name="check" size={12} /></span><span class="sr">{"Reviewed: "}</span>{/if}{i + 1}. #{p.number} {p.title}
            </button>
          </li>
        {/each}
      </ol>
      {#if above && (sent || marked)}<button type="button" class="btn sm primary" data-testid="stack-next" onclick={() => toPr(above)}>Next: #{above.number}</button>{/if}
    </nav>
  {/if}

  {#if problem === "NotCloned"}
    <div class="middle" data-testid="review-uncloned">
      <h3>This repo is not cloned</h3>
      <p>The changes are read from a clone on this machine. Clone {pr.repo_full_name} to review it here.</p>
      <div class="actions">
        <button type="button" class="btn primary" data-testid="review-clone" disabled={cloning} onclick={() => void clone(true)}>{cloning ? "Cloning…" : "Clone it"}</button>
        {#if cloning}
          <button type="button" class="btn" onclick={() => void api.cancelCloneRepo(pr.repo_id)}>Cancel</button>
        {:else if cloneError && httpsMightHelp(cloneError)}
          <button type="button" class="btn" onclick={() => void clone(false)}>Try HTTPS</button>
        {/if}
      </div>
      {#if cloneError && isFailure(cloneError)}<p role="alert">{MESSAGES[cloneError]}</p>{/if}
      {#if cloneError === "CloneRunning"}<p role="status">It is being cloned already. Open the review again when that is done.</p>{/if}
    </div>
  {:else if problem}
    <div class="middle">
      <p role="alert" data-testid="review-problem" data-code={problem}>{PROBLEMS[problem]}</p>
      <button type="button" class="btn" onclick={() => void load()}>Try again</button>
    </div>
  {:else if !data}
    <div class="middle"><p role="status">Reading the changes…</p></div>
  {:else}
    <div class="tools">
      {#if since}
        <div class="seg" role="group" aria-label="Which changes">
          <button type="button" aria-pressed={scope === "all"} data-testid="scope-all" onclick={() => setScope("all")}>All changes <span class="n">{data.files.length}</span></button>
          <button
            type="button"
            aria-pressed={scope === "since"}
            data-testid="scope-since"
            disabled={!since.files}
            title={since.files
              ? `Your last review: ${since.on_github ? "on GitHub" : "marked here"}, ${new Date(since.at).toLocaleString()}`
              : "The version you reviewed is gone from GitHub and from your clone"}
            onclick={() => setScope("since")}>Since my review, {day(since.at)} <span class="n">{since.files?.length ?? "?"}</span></button>
        </div>
      {/if}
      <div class="seg" role="group" aria-label="Layout">
        <button type="button" aria-pressed={prefs.mode === "unified"} onclick={() => setPrefs({ mode: "unified" })}>Unified</button>
        <button type="button" aria-pressed={prefs.mode === "split"} data-testid="mode-split" onclick={() => setPrefs({ mode: "split" })}>Side by side</button>
      </div>
      <label><input type="checkbox" checked={prefs.hideWhitespace} data-testid="hide-whitespace" onchange={(e) => setPrefs({ hideWhitespace: e.currentTarget.checked })} />Hide whitespace</label>
      {#if ciHere.length}
        <button type="button" class="btn sm" data-testid="ci-next" title="Go to the next message from a failing check (e)" onclick={nextCi}><span class="bad"><Icon name="xc" size={14} /></span>Failing checks: {ciHere.length}</button>
      {/if}
      {#if unchecked.length}
        <button type="button" class="btn sm" data-testid="staged-next" title="Go to the next comment an assistant staged (i)" onclick={nextUnchecked}><Icon name="eye" size={14} />To check: {unchecked.length}</button>
      {/if}
      {#if stagedLater}<span class="warn" role="status" data-testid="staged-later">An assistant commented on newer commits. <button type="button" class="btn sm" disabled={!!composing || editing !== null} title={composing || editing !== null ? "Save the comment you are writing first" : undefined} onclick={() => void reload()}>Show them</button></span>{/if}
      {#if data.offline}<span class="warn" role="status" data-testid="review-offline">GitHub could not be reached. These are the changes fetched before.</span>{/if}
      {#if scope === "since" && since && !since.exact}<span class="warn" role="status" data-testid="review-inexact">The base branch changed too, so some lines here may come from it.</span>{/if}
      {#if data.more_threads}<span class="warn" role="status" data-testid="threads-more">Only the newest review threads are shown. Older ones are on GitHub.</span>{/if}
      {#if saveFailed}<span class="warn" role="alert">That could not be saved.</span>{/if}
    </div>
    <div class="panes" class:finding={!!find}>
      <nav class="tree" aria-label="Changed files">
        <button type="button" class="about" aria-current={about} data-testid="about-open" title="What the pull request is for, and what people wrote about it (a)" onclick={() => { if (!about) showAbout(); }}>
          <Icon name="reply" size={13} /><span class="name">Description and conversation</span>{#if data.talk.said.length}<span class="n">{data.talk.said.length}</span>{/if}{#if talkNew}<span class="n new" data-testid="about-new">{talkNew} new</span>{/if}
        </button>
        {#if own}
          <div class="seg order" role="group" aria-label="What to go through">
            <button type="button" aria-pressed={pane === "files"} data-testid="pane-files" title="The changed files (t)" onclick={() => (pane = "files")}>Files</button>
            <button type="button" aria-pressed={pane === "feedback"} data-testid="pane-feedback" title="What reviewers said, to work through (t)" onclick={() => (pane = "feedback")}>Feedback <span class="n">{feedback.filter((t) => !settled(t)).length}</span></button>
          </div>
        {/if}
        {#if pane === "feedback"}
          <Feedback threads={feedback} at={feedbackId} onpick={pickFeedback} ondone={(t, on) => void setDone(t, on)} />
        {:else}
        <input type="search" placeholder="Filter files" aria-label="Filter files" bind:value={filter} onkeydown={(e) => { if (e.key === "Escape" && filter) { e.preventDefault(); filter = ""; } }} />
        <div class="seg order" role="group" aria-label="Order of files">
          <button type="button" aria-pressed={!reading} data-testid="order-folders" title="By folder (o)" onclick={() => setPrefs({ order: "folders" })}>Folders</button>
          <button type="button" aria-pressed={reading} data-testid="order-reading" title="What the change is about first, then tests, docs and generated files (o)" onclick={() => setPrefs({ order: "reading" })}>Reading order</button>
        </div>
        <ul>
          {#each rows as r (r.t === "dir" ? `d:${r.path}` : `f:${r.file.path}`)}
            {#if r.t === "dir"}
              <li>
                <button type="button" class="dir" style="padding-left:{8 + r.depth * 12}px" aria-expanded={!shut.has(r.path)} onclick={() => toggleDir(r.path)}>
                  <Icon name={shut.has(r.path) ? "chevron" : "chevdown"} size={11} /><span class="name">{r.name}</span>{#if r.count}<span class="n">{r.count}</span>{/if}
                </button>
              </li>
            {:else}
              <li class="f" class:on={r.file.path === path} class:seen={r.file.viewed}>
                <button type="button" style="padding-left:{8 + r.depth * 12}px" data-testid="review-file" data-path={r.file.path} aria-current={r.file.path === path} title={r.file.old_path ? `${r.file.old_path} → ${r.file.path}` : r.file.path} onclick={() => go(r.file)}>
                  <span class="dot {r.file.status}" title={WORD[r.file.status] ?? "Modified"}></span><span class="name">{r.name}{#if r.dir}<span class="in">{r.dir}</span>{/if}</span>
                  {#if ciIn(r.file.path).length}<span class="bad" title="Messages from failing checks"><Icon name="xc" size={12} />{ciIn(r.file.path).length}</span>{/if}
                  {#if count(r.file.path) || newIn(r.file.path)}<span class="talk" title={newIn(r.file.path) ? "Comments, some of them new" : "Comments"}><Icon name="thread" size={12} />{count(r.file.path) || ""}{#if newIn(r.file.path)}<span data-testid="file-new">new</span>{/if}</span>{/if}
                  {#if r.file.additions}<span class="add">+{r.file.additions}</span>{/if}
                  {#if r.file.deletions}<span class="del">−{r.file.deletions}</span>{/if}
                </button>
                <input type="checkbox" checked={r.file.viewed} aria-label="Viewed: {r.file.path}" onchange={() => void toggleViewed(r.file, false)} />
              </li>
            {/if}
          {/each}
        </ul>
        {#if files.length && !matching.length}<p class="none">No file matches.</p>{/if}
        {#if ciElsewhere.length}
          <details class="elsewhere" data-testid="ci-elsewhere">
            <summary>Failing checks in files this PR does not change: {ciElsewhere.length}</summary>
            {#each ciElsewhere as c, i (i)}<p class="where">{c.path}</p><CiCard note={c} place />{/each}
          </details>
        {/if}
        {/if}
      </nav>
      <main bind:this={body}>
        {#if about}
          <About title={pr.title} body={data.body} talk={data.talk} prId={pr.node_id} oncomment={comment} onseen={seenTalk} />
        {:else if loose}
          <div class="head"><span class="path">{loose.path}</span><span class="tag">Not in the changes any more</span></div>
          <div class="notes">{@render note({ key: `t${loose.id}`, anchor: loose.anchor, draft: null, thread: loose }, null)}</div>
        {:else if !files.length}
          <div class="middle">
            <p data-testid="review-empty">
              {scope === "since" ? "Nothing changed since your review." : data.merged ? "The base branch already has these commits, so there is nothing left to compare." : "This pull request changes no files."}
            </p>
          </div>
        {:else if file}
          <div class="head">
            <span class="path" data-testid="review-path">{#if file.old_path}<span class="was">{file.old_path} →</span> {/if}{file.path}</span>
            {#if WORD[file.status]}<span class="tag">{WORD[file.status]}</span>{/if}
            {#if both}
              <div class="seg" role="group" aria-label="Show as">
                <button type="button" aria-pressed={!asText} onclick={() => (asText = false)}>Image</button>
                <button type="button" aria-pressed={asText} data-testid="as-text" onclick={() => (asText = true)}>Code</button>
              </div>
            {/if}
            {#if current && "diff" in current && typeof current.diff === "object"}
              <button type="button" class="btn sm" title="Show or fold the lines that did not change (x)" onclick={() => text?.toggleAll()}>Unchanged lines</button>
            {/if}
            <button type="button" class="btn sm" data-testid="find-open" title="Find a name or any text in the whole repo (g). Ctrl or Cmd and a click on a name finds it." onclick={() => openFind()}>Find in repo</button>
            {#if whole}<button type="button" class="btn sm" data-testid="comment-file" title="Comment on the whole file (f)" onclick={() => compose("File")}>Comment on file</button>{/if}
            <label class="viewed"><input type="checkbox" checked={file.viewed} data-testid="viewed" onchange={() => void toggleViewed(file, true)} />Viewed</label>
          </div>
          {#key `${scope}:${file.path}`}
            {@const ciAbove = ciFile.filter((c) => !ciInline(c))}
            {#if onFile.length || writingOnFile || ciAbove.length}
              <div class="notes">
                {#each ciAbove as c, i (i)}<CiCard note={c} place />{/each}
                {#each onFile as i (i.key)}{@render note(i, null)}{/each}
                {#if writingOnFile}{@render writer()}{/if}
              </div>
            {/if}
            {#if file.submodule}
              <p class="none">The submodule moved from {file.old_blob?.slice(0, 10) ?? "nothing"} to {file.new_blob?.slice(0, 10) ?? "nothing"}.</p>
            {:else if file.old_blob === file.new_blob}
              <p class="none">{file.old_path ? "Renamed without other changes." : "Only the file's permissions changed."}</p>
            {:else if isImage}
              <ImageDiff {api} prId={pr.node_id} {file} mode={prefs.image} onmode={(image) => setPrefs({ image })}
                {marks} {drawing} ondrawing={(on) => { composing = null; drawing = on; }} onmark={whole ? (a) => compose({ Area: a }) : undefined} onpick={pick} />
              {#if areas.length || composingArea}
                <div class="notes">
                  {#each areas as i, n (i.key)}{@render note(i, n + 1)}{/each}
                  {#if composingArea}{@render writer()}{/if}
                </div>
              {/if}
            {:else if file.binary}
              <p class="none">A binary file. There is no text to compare.</p>
            {:else if !current}
              <p class="none" role="status">Reading the file…</p>
            {:else if "error" in current}
              <p class="none" role="alert">{current.error}</p>
            {:else if current.diff === "Binary"}
              <p class="none">A binary file. There is no text to compare.</p>
            {:else if current.diff === "TooLarge"}
              <p class="none">This file is too large to show here.</p>
            {:else}
              {@const t = current.diff.Text}
              {#if !t.changes.length}<p class="none">{prefs.hideWhitespace ? "Only whitespace changed." : "No lines changed."}</p>{/if}
              {#key current.key}
                <TextDiff bind:this={text} path={file.path} oldPath={file.old_path} before={t.old} after={t.new} changes={t.changes} mode={prefs.mode} {fromEnd}
                  hunks={hunks?.key === hunkKey ? hunks?.list : []} {oldSide} {spots} picked={composingLines} onpick={(l) => compose({ Lines: l })} {below} moves={oldSide ? movesIn(moved, file.path) : []} onjump={goToLine} onname={(w) => openFind(w, true)} />
              {/key}
            {/if}
          {/key}
        {/if}
      </main>
      {#if find}
        <FindPanel {api} prId={pr.node_id} ask={find} inPr={(p) => !!data?.files.some((f) => f.path === p)} onshow={(p, line) => goToLine({ path: p, spot: { old: false, line } })} onclose={() => { find = null; dialog?.focus(); }} />
      {/if}
    </div>
    <footer aria-label="Keys">
      <span><Kbd keys="j k" /> {pane === "feedback" ? "feedback" : "file"}</span>
      {#if own}<span><Kbd keys="t" /> {pane === "feedback" ? "files" : "feedback"}</span>{/if}
      <span><Kbd keys="a" /> description</span>
      <span><Kbd keys="n p" /> change</span>
      <span><Kbd keys="v" /> viewed</span>
      <span><Kbd keys="c" /> {isImage ? "mark an area" : "comment"}</span>
      <span><Kbd keys="f" /> comment on file</span>
      <span><Kbd keys="r" /> finish review</span>
      <span><Kbd keys="u" /> layout</span>
      <span><Kbd keys="h" /> whitespace</span>
      <span><Kbd keys="x" /> unchanged lines</span>
      <span><Kbd keys="o" /> order of files</span>
      {#if stack.length}<span><Kbd keys="[ ]" /> stack</span>{/if}
      <span><Kbd keys="g" /> find in repo</span>
      {#if ciHere.length}<span><Kbd keys="e" /> failing checks</span>{/if}
      {#if unchecked.length}<span><Kbd keys="i" /> to check</span>{/if}
      {#if since?.files}<span><Kbd keys="s" /> since my review</span>{/if}
      {#if isImage}<span><Kbd keys="1–4" /> image view</span>{/if}
      <span><Kbd keys="Esc" /> close</span>
    </footer>
  {/if}
  {#if finishing && data}
    <FinishPanel anchor={finishButton} account="{pr.repo_full_name}#{pr.number}" own={data.own} drafts={outgoing} unchecked={unchecked.length} bind:summary bind:choice {sending} error={submitError}
      onsummary={summaryTyped} onshow={show} onunchecked={nextUnchecked} ondelete={(d) => void drop(d)} onsubmit={(anyway) => void submit(anyway)} onreload={() => void reload()} onclose={closeFinish} />
  {/if}
</div>

<style>
  .review { position: fixed; inset: 0; z-index: 40; display: flex; flex-direction: column; background: var(--surface); color: var(--text); outline: none; }
  header, .tools, footer { display: flex; align-items: center; gap: var(--s-3); padding: var(--s-2) var(--s-4); border-bottom: 1px solid var(--border); flex: none; }
  .what { flex: 1; min-width: 0; display: flex; align-items: baseline; gap: var(--s-2); }
  .ref { font: var(--t-mono); color: var(--muted); white-space: nowrap; }
  h2 { margin: 0; font: var(--t-heading); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  h3 { margin: 0; font: var(--t-heading); }
  .count { font: var(--t-chip); color: var(--text-2); white-space: nowrap; }
  .session { font-variant-numeric: tabular-nums; }
  .session.over { color: var(--fail-fg); }
  progress { appearance: none; width: 96px; height: 6px; border: 0; border-radius: var(--r-pill); overflow: hidden; background: var(--hover); }
  progress::-webkit-progress-bar { background: var(--hover); }
  progress::-webkit-progress-value { background: var(--primary); }
  .ok { display: inline-flex; align-items: center; gap: var(--s-1); color: var(--ok-fg); font: var(--t-chip); }
  .tools { flex-wrap: wrap; }
  .tools label, .viewed { display: inline-flex; align-items: center; gap: var(--s-2); cursor: pointer; white-space: nowrap; }
  .warn { padding: var(--s-1) var(--s-2); border-radius: var(--r-sm); background: var(--attn-bg); color: var(--attn-fg); font: var(--t-chip); line-height: 1.4; }
  .review :global(.seg) { display: inline-flex; border: 1px solid var(--border-2); border-radius: var(--r-md); overflow: hidden; }
  .review :global(.seg button) { height: 28px; padding: 0 var(--s-3); border: 0; background: var(--surface); color: var(--text-2); font: var(--t-chip); font-weight: 500; cursor: pointer; white-space: nowrap; }
  .review :global(.seg button + button) { border-left: 1px solid var(--border-2); }
  .review :global(.seg button:hover:not(:disabled)) { background: var(--hover); }
  .review :global(.seg button[aria-pressed="true"]) { background: var(--sel); color: var(--text); }
  .review :global(.seg button:disabled) { opacity: 0.5; cursor: default; }
  .review :global(.seg button:focus-visible) { outline-offset: -2px; }
  .n { color: var(--muted); font-variant-numeric: tabular-nums; }
  .n.new { color: var(--needs-fg); }
  .stack { display: flex; align-items: center; gap: var(--s-3); padding: var(--s-1) var(--s-4); border-bottom: 1px solid var(--border); background: var(--bg); flex: none; }
  .stack ol { flex: 1; min-width: 0; display: flex; gap: var(--s-1); margin: 0; padding: 0; overflow-x: auto; list-style: none; }
  .stack li { flex: 0 1 auto; min-width: 64px; max-width: 280px; }
  .stack li button { display: block; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--text-2); }
  .stack li button[aria-current] { border-radius: var(--r-sm); background: var(--sel); color: var(--text); font-weight: 600; }
  .stack .ok { margin-right: 2px; vertical-align: -2px; }
  .sr { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
  .panes { flex: 1; min-height: 0; display: grid; grid-template-columns: clamp(200px, 24vw, 340px) minmax(0, 1fr); }
  .panes.finding { grid-template-columns: minmax(180px, 220px) minmax(0, 1fr) minmax(340px, 38%); }
  .tree { overflow: auto; border-right: 1px solid var(--border); padding: var(--s-2); }
  .tree input[type="search"] { width: 100%; height: 28px; margin-bottom: var(--s-2); padding: 0 var(--s-2); border: 1px solid var(--border-2); border-radius: var(--r-sm); background: var(--surface); color: var(--text); font: var(--t-body); }
  .about { display: flex; align-items: center; gap: var(--s-1_5); width: 100%; height: 28px; margin-bottom: var(--s-2); padding: 0 var(--s-2); border: 0; border-radius: var(--r-sm); background: none; color: var(--text); font: var(--t-body); text-align: left; cursor: pointer; }
  .about:hover { background: var(--hover); }
  .about[aria-current="true"] { background: var(--sel); }
  ul { margin: 0; padding: 0; list-style: none; }
  li { display: flex; align-items: center; border-radius: var(--r-sm); }
  li.f { padding-right: var(--s-2); }
  li button { flex: 1; min-width: 0; display: flex; align-items: center; gap: var(--s-1_5); height: 26px; padding: 0 var(--s-2); border: 0; background: none; color: var(--text); font: var(--t-body); text-align: left; cursor: pointer; }
  li:hover { background: var(--hover); }
  li.on { background: var(--sel); }
  li.seen .name { color: var(--muted); }
  .dir { color: var(--text-2); }
  .bad { display: inline-flex; align-items: center; gap: 2px; color: var(--fail-fg); }
  .elsewhere { margin-top: var(--s-3); padding-top: var(--s-2); border-top: 1px solid var(--border); }
  .elsewhere summary { padding: var(--s-1) var(--s-2); color: var(--text-2); cursor: pointer; }
  .where { margin: var(--s-2) 0 var(--s-1); font: var(--t-mono); color: var(--muted); overflow-wrap: anywhere; }
  .in { margin-left: var(--s-1_5); color: var(--muted); }
  .order { display: flex; margin-bottom: var(--s-2); }
  .order button { flex: 1; }
  .name { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .dot { flex: none; width: 7px; height: 7px; border-radius: 2px; background: var(--muted); }
  .dot.added { background: var(--ok-fg); }
  .dot.removed { background: var(--fail-fg); }
  .dot.renamed { background: var(--needs); }
  .add, .del { font: var(--t-mono); }
  .add { color: var(--ok-fg); }
  .del { color: var(--fail-fg); }
  main { overflow: auto; min-width: 0; }
  .head { position: sticky; top: 0; z-index: 2; display: flex; align-items: center; gap: var(--s-3); padding: var(--s-2) var(--s-4); background: var(--surface); border-bottom: 1px solid var(--border); }
  .path { flex: 1; min-width: 0; font: var(--t-mono); overflow-wrap: anywhere; }
  .was { color: var(--muted); }
  .tag { padding: 2px var(--s-2); border-radius: var(--r-xs); background: var(--neutral-bg); color: var(--neutral-fg); font: var(--t-chip); }
  .badge { min-width: 18px; padding: 2px 5px; border-radius: var(--r-pill); background: var(--on-primary); color: var(--primary); font: var(--t-label); text-align: center; }
  .btn:not(.primary) .badge { background: var(--needs-bg); color: var(--needs-fg); }
  .talk { display: inline-flex; align-items: center; gap: 2px; color: var(--needs-fg); font: var(--t-mono); }
  .notes { display: flex; flex-direction: column; gap: var(--s-2); padding: var(--s-3) var(--s-4); }
  /* One look for every comment: mine, on GitHub, and being written. */
  .review :global(.note) { max-width: 760px; margin: 0; padding: var(--s-3); display: flex; flex-direction: column; gap: var(--s-2); border: 1px solid var(--border-2); border-radius: var(--r-md); background: var(--surface); font: var(--t-body); }
  .review :global(details.note) { display: block; }
  .review :global(details.note > * + *) { margin-top: var(--s-2); }
  .review :global([data-note] + *) { margin-top: var(--s-2); }
  .notes :global([data-note] + *) { margin-top: 0; }
  .review :global(.note-head) { display: flex; align-items: center; gap: var(--s-2); min-height: 20px; }
  .review :global(.note-foot) { display: flex; align-items: center; justify-content: flex-end; gap: var(--s-2); }
  .review :global(.note .acts) { margin-left: auto; display: inline-flex; gap: var(--s-1); }
  .review :global(.note .act) { display: inline-flex; align-items: center; gap: var(--s-1); padding: 2px var(--s-1_5); border: 0; border-radius: var(--r-xs); background: none; color: var(--text-2); font: var(--t-chip); font-weight: 500; cursor: pointer; }
  .review :global(.note .act:disabled) { opacity: 0.55; cursor: default; }
  .review :global(.note .act:hover:not(:disabled)) { background: var(--hover); }
  .review :global(.note .chip) { display: inline-flex; align-items: center; gap: var(--s-1); padding: 3px var(--s-1_5); border-radius: var(--r-xs); font: var(--t-label); }
  .review :global(.note .chip.ask) { background: var(--attn-bg); color: var(--attn-fg); }
  .review :global(.note .chip.wait) { background: var(--wait-bg); color: var(--wait-fg); }
  .review :global(.note .chip.done) { background: var(--done-bg); color: var(--done-fg); }
  .review :global(.note .pin) { min-width: 18px; height: 18px; border-radius: var(--r-pill); background: var(--needs); color: var(--on-primary); font: var(--t-label); line-height: 18px; text-align: center; }
  .none { margin: var(--s-4); color: var(--muted); }
  .middle { flex: 1; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: var(--s-3); padding: var(--s-6); text-align: center; }
  .middle p { margin: 0; max-width: 56ch; color: var(--text-2); }
  .actions { display: flex; gap: var(--s-2); }
  footer span { display: inline-flex; align-items: center; gap: var(--s-1_5); }
  footer { flex-wrap: wrap; border-bottom: 0; border-top: 1px solid var(--border); gap: var(--s-1) var(--s-3); color: var(--muted); font: var(--t-chip); font-weight: 500; }
</style>
