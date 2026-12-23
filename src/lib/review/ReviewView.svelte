<script lang="ts">
  // The review view (U58 to U61): a PR's changes over the whole window, read
  // from the local clone. The tree on the left, one file at a time in the
  // middle. Nothing here is sent to GitHub: viewed files and the reviewed
  // mark stay on this machine.
  import { onMount } from "svelte";
  import type { Api } from "../api";
  import type { FileDiff, ReviewData_Serialize, ReviewError, ReviewFile } from "../bindings";
  import { openOverlay } from "../keyboard/overlayFocus";
  import { MESSAGES, httpsMightHelp, isFailure, type CloneFailure } from "../repos/failures";
  import Icon from "../shell/Icon.svelte";
  import Kbd from "../ui/Kbd.svelte";
  import ImageDiff from "./ImageDiff.svelte";
  import TextDiff from "./TextDiff.svelte";
  import { IMAGE_MODES, loadPrefs, savePrefs, type ReviewPrefs } from "./prefs";
  import { treeOrder, treeRows } from "./tree";

  let {
    api,
    pr,
    onclose,
  }: {
    api: Pick<Api, "openReview" | "reviewFile" | "reviewImage" | "setFileViewed" | "setReviewed" | "cloneRepo" | "cancelCloneRepo">;
    pr: { node_id: string; repo_id: number; repo_full_name: string; number: number; title: string };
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
  let closed = $state.raw<ReadonlySet<string>>(new Set());
  let path = $state<string | null>(null);
  /** The current file was entered backwards, so it starts at its last change. */
  let fromEnd = $state(false);
  let saveFailed = $state(false);
  /** Marked reviewed in this window; Undo puts the earlier mark back. */
  let marked = $state(false);
  let alive = true;

  const since = $derived(data?.since ?? null);
  const files = $derived<ReviewFile[]>(treeOrder((scope === "since" ? since?.files : data?.files) ?? []));
  const matching = $derived(filter.trim() ? files.filter((f) => f.path.toLowerCase().includes(filter.trim().toLowerCase())) : files);
  const rows = $derived(treeRows(matching, filter.trim() ? new Set() : closed));
  const file = $derived(files.find((f) => f.path === path) ?? null);
  const seen = $derived(files.filter((f) => f.viewed).length);
  const day = (iso: string) => new Date(iso).toLocaleDateString([], { day: "numeric", month: "short" });

  async function load() {
    data = null;
    problem = null;
    const r = await api.openReview(pr.node_id);
    if (!alive) return;
    if (!("ok" in r)) {
      problem = r.error;
      return;
    }
    data = r.ok;
    // Coming back to a PR: what is new since then is what there is to read.
    setScope(r.ok.since?.files?.length ? "since" : "all");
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

  let body: HTMLElement | undefined = $state();
  let text: TextDiff | undefined = $state();
  function go(f: ReviewFile | null, end = false) {
    if (f?.path === path) return;
    path = f?.path ?? null;
    fromEnd = end;
    asText = false;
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
    if (e.ctrlKey || e.metaKey || e.altKey || e.isComposing || e.defaultPrevented || !data) return;
    if (e.target instanceof HTMLInputElement && e.target.type === "search") return;
    const act: Record<string, () => void> = {
      j: () => stepFile(1),
      k: () => stepFile(-1),
      n: () => stepChange(1),
      p: () => stepChange(-1),
      v: () => { if (file && !e.repeat) void toggleViewed(file, true); },
      u: () => setPrefs({ mode: prefs.mode === "split" ? "unified" : "split" }),
      h: () => setPrefs({ hideWhitespace: !prefs.hideWhitespace }),
      x: () => text?.toggleAll(),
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
    void load();
    const release = dialog ? openOverlay(dialog, onclose) : () => {};
    // Tab stays in this window: what is behind it cannot be seen.
    const keepIn = (e: FocusEvent) => {
      if (dialog && e.target instanceof Node && !dialog.contains(e.target)) dialog.focus();
    };
    document.addEventListener("focusin", keepIn);
    return () => {
      alive = false;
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

<div class="review" role="dialog" aria-modal="true" aria-label="Review changes" tabindex="-1" bind:this={dialog} data-testid="review-view">
  <header>
    <div class="what">
      <span class="ref">{pr.repo_full_name}#{pr.number}</span>
      <h2>{pr.title}</h2>
    </div>
    {#if data && files.length}
      <span class="count" data-testid="review-progress">{seen} of {files.length} viewed</span>
      <progress max={files.length} value={seen} aria-label="Files viewed"></progress>
    {/if}
    {#if data}
      {#if marked}
        <span class="ok" role="status" data-testid="review-marked"><Icon name="check" size={14} />Reviewed</span>
        <button type="button" class="btn sm" onclick={() => void mark(false)}>Undo</button>
      {:else}
        <button
          type="button"
          class="btn sm"
          class:primary={files.length > 0 && seen === files.length}
          data-testid="review-mark"
          title="Remembers this version on this machine, so next time you see only what changed. Nothing is sent to GitHub."
          onclick={() => void mark(true)}>Mark as reviewed</button>
      {/if}
    {/if}
    <button type="button" class="btn sm" aria-label="Close review" title="Close (Esc)" onclick={onclose}><Icon name="x" size={14} /></button>
  </header>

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
      {#if data.offline}<span class="warn" role="status" data-testid="review-offline">GitHub could not be reached. These are the changes fetched before.</span>{/if}
      {#if scope === "since" && since && !since.exact}<span class="warn" role="status" data-testid="review-inexact">The base branch changed too, so some lines here may come from it.</span>{/if}
      {#if saveFailed}<span class="warn" role="alert">That could not be saved.</span>{/if}
    </div>
    <div class="panes">
      <nav class="tree" aria-label="Changed files">
        <input type="search" placeholder="Filter files" aria-label="Filter files" bind:value={filter} onkeydown={(e) => { if (e.key === "Escape" && filter) { e.preventDefault(); filter = ""; } }} />
        <ul>
          {#each rows as r (r.t === "dir" ? `d:${r.path}` : `f:${r.file.path}`)}
            {#if r.t === "dir"}
              <li>
                <button type="button" class="dir" style="padding-left:{8 + r.depth * 12}px" aria-expanded={!closed.has(r.path) || !!filter.trim()} onclick={() => toggleDir(r.path)}>
                  <Icon name={closed.has(r.path) && !filter.trim() ? "chevron" : "chevdown"} size={11} /><span class="name">{r.name}</span>
                </button>
              </li>
            {:else}
              <li class="f" class:on={r.file.path === path} class:seen={r.file.viewed}>
                <button type="button" style="padding-left:{8 + r.depth * 12}px" data-testid="review-file" data-path={r.file.path} aria-current={r.file.path === path} title={r.file.old_path ? `${r.file.old_path} → ${r.file.path}` : r.file.path} onclick={() => go(r.file)}>
                  <span class="dot {r.file.status}" title={WORD[r.file.status] ?? "Modified"}></span><span class="name">{r.name}</span>
                  {#if r.file.additions}<span class="add">+{r.file.additions}</span>{/if}
                  {#if r.file.deletions}<span class="del">-{r.file.deletions}</span>{/if}
                </button>
                <input type="checkbox" checked={r.file.viewed} aria-label="Viewed: {r.file.path}" onchange={() => void toggleViewed(r.file, false)} />
              </li>
            {/if}
          {/each}
        </ul>
        {#if files.length && !matching.length}<p class="none">No file matches.</p>{/if}
      </nav>
      <main bind:this={body}>
        {#if !files.length}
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
              <button type="button" class="btn sm" title="Show or fold unchanged lines (x)" onclick={() => text?.toggleAll()}>Whole file</button>
            {/if}
            <label class="viewed"><input type="checkbox" checked={file.viewed} data-testid="viewed" onchange={() => void toggleViewed(file, true)} />Viewed</label>
          </div>
          {#key `${scope}:${file.path}`}
            {#if file.submodule}
              <p class="none">The submodule moved from {file.old_blob?.slice(0, 10) ?? "nothing"} to {file.new_blob?.slice(0, 10) ?? "nothing"}.</p>
            {:else if file.old_blob === file.new_blob}
              <p class="none">{file.old_path ? "Renamed without other changes." : "Only the file's permissions changed."}</p>
            {:else if isImage}
              <ImageDiff {api} prId={pr.node_id} {file} mode={prefs.image} onmode={(image) => setPrefs({ image })} />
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
                <TextDiff bind:this={text} path={file.path} oldPath={file.old_path} before={t.old} after={t.new} changes={t.changes} mode={prefs.mode} {fromEnd} />
              {/key}
            {/if}
          {/key}
        {/if}
      </main>
    </div>
    <footer aria-label="Keys">
      <span><Kbd keys="j" /> <Kbd keys="k" /> file</span>
      <span><Kbd keys="n" /> <Kbd keys="p" /> change</span>
      <span><Kbd keys="v" /> viewed</span>
      <span><Kbd keys="u" /> layout</span>
      <span><Kbd keys="h" /> whitespace</span>
      <span><Kbd keys="x" /> whole file</span>
      {#if since?.files}<span><Kbd keys="s" /> since my review</span>{/if}
      {#if isImage}<span><Kbd keys="1" /> to <Kbd keys="4" /> image view</span>{/if}
      <span><Kbd keys="Esc" /> close</span>
    </footer>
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
  .panes { flex: 1; min-height: 0; display: grid; grid-template-columns: clamp(200px, 24vw, 340px) minmax(0, 1fr); }
  .tree { overflow: auto; border-right: 1px solid var(--border); padding: var(--s-2); }
  .tree input[type="search"] { width: 100%; height: 28px; margin-bottom: var(--s-2); padding: 0 var(--s-2); border: 1px solid var(--border-2); border-radius: var(--r-sm); background: var(--surface); color: var(--text); font: var(--t-body); }
  ul { margin: 0; padding: 0; list-style: none; }
  li { display: flex; align-items: center; border-radius: var(--r-sm); }
  li.f { padding-right: var(--s-2); }
  li button { flex: 1; min-width: 0; display: flex; align-items: center; gap: var(--s-1_5); height: 26px; padding: 0 var(--s-2); border: 0; background: none; color: var(--text); font: var(--t-body); text-align: left; cursor: pointer; }
  li:hover { background: var(--hover); }
  li.on { background: var(--sel); }
  li.seen .name { color: var(--muted); }
  .dir { color: var(--text-2); }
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
  .none { margin: var(--s-4); color: var(--muted); }
  .middle { flex: 1; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: var(--s-3); padding: var(--s-6); text-align: center; }
  .middle p { margin: 0; max-width: 56ch; color: var(--text-2); }
  .actions { display: flex; gap: var(--s-2); }
  footer { flex-wrap: wrap; border-bottom: 0; border-top: 1px solid var(--border); color: var(--muted); font: var(--t-label); padding-block: var(--s-1_5); }
</style>
