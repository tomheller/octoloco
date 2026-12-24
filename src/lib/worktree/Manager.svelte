<script lang="ts">
  // U28: lists every recorded worktree. Removing one takes two steps: the
  // Remove button asks for confirmation, then the clean-status check runs and
  // the removal is refused when the worktree has uncommitted changes (W2).
  import Icon from "../shell/Icon.svelte";
  import EmptyState from "../ui/EmptyState.svelte";
  import Select from "../ui/Select.svelte";
  import { recall, remember, showTree, sortTrees, TREE_SHOW, TREE_SORT } from "../repos/listing";
  type Recorded = { id: number; path: string; branch: string; head_sha: string; pr_closed?: boolean; managed?: boolean; repo?: string; contributed?: boolean; created_at?: string };

  let {
    worktrees = [],
    root = "",
    isClean,
    onremove,
    onlaunch = null,
    onscan = undefined,
    onOpenRepos = undefined,
  }: {
    worktrees?: Recorded[];
    /** The code root: paths under it are shown relative to it. */
    root?: string;
    isClean: (path: string) => Promise<boolean>;
    onremove: (path: string) => Promise<void>;
    /** Opens a worktree in the configured editor or terminal; without it those buttons are not shown. */
    /** Looks on disk for worktrees made outside the app; resolves to what it found, in words. */
    onscan?: () => Promise<string>;
    /** Opens the Repos view, where clones come from. */
    onOpenRepos?: () => void;
    onlaunch?: ((path: string, target: "editor" | "terminal") => void) | null;
  } = $props();

  /** `path` without the code root in front (root may be written "~/code"); the full path otherwise. */
  export function relToRoot(path: string, root: string): string {
    const r = root.replace(/\/+$/, "");
    if (!r) return path;
    if (path.startsWith(`${r}/`)) return path.slice(r.length + 1);
    if (r.startsWith("~/")) {
      const tail = r.slice(1);
      const i = path.indexOf(`${tail}/`);
      if (i >= 0) return path.slice(i + tail.length + 1);
    }
    return path;
  }

  let filter = $state("");
  let show = $state(recall("octoloco.worktrees.show", TREE_SHOW));
  let sort = $state(recall("octoloco.worktrees.sort", TREE_SORT));
  const shown = $derived(
    sortTrees(
      worktrees.filter((w) => {
        const q = filter.trim().toLowerCase();
        return showTree(w, show) && (q === "" || `${w.repo ?? ""} ${w.path} ${w.branch}`.toLowerCase().includes(q));
      }),
      sort,
    ),
  );
  // W6: worktrees of merged or closed PRs are offered for cleanup, all at once
  // after one confirmation; each still gets the clean-status check (W2).
  const closed = $derived(worktrees.filter((w) => w.pr_closed && w.managed !== false));
  let scanning = $state(false);
  let scanNote = $state<string | null>(null);
  async function scan() {
    if (!onscan || scanning) return;
    scanning = true;
    try {
      scanNote = await onscan();
    } catch {
      scanNote = "The folders could not be searched.";
    } finally {
      scanning = false;
    }
  }
  let askClean = $state(false);
  async function cleanClosed() {
    if (busy) return;
    busy = true;
    message = null;
    let removed = 0;
    const kept: string[] = [];
    for (const wt of closed) {
      try {
        if (!(await isClean(wt.path))) {
          kept.push(wt.path);
          continue;
        }
        await onremove(wt.path);
        removed += 1;
      } catch {
        kept.push(wt.path);
      }
    }
    message =
      `Removed ${removed} ${removed === 1 ? "worktree" : "worktrees"}.` +
      (kept.length ? ` Kept ${kept.length} with uncommitted changes or errors: ${kept.join(", ")}.` : "");
    askClean = false;
    busy = false;
  }
  let pending = $state<string | null>(null);
  let message = $state<string | null>(null);
  let busy = $state(false);

  async function confirmRemove(path: string) {
    if (busy) return;
    busy = true;
    message = null;
    try {
      if (!(await isClean(path))) {
        message = `${path} has uncommitted changes and was not removed.`;
        return;
      }
      await onremove(path);
      message = `Removed ${path}.`;
    } catch (e) {
      // onremove may throw the backend's refusal text (for example Dirty).
      message = e instanceof Error && e.message ? e.message : `${path} could not be removed.`;
    } finally {
      pending = null;
      busy = false;
    }
  }
</script>

<section class="worktree-manager" aria-labelledby="worktree-manager-title">
  <header class="head">
    <h2 id="worktree-manager-title">Worktrees</h2>
    <span class="sub">{worktrees.length} {worktrees.length === 1 ? "worktree" : "worktrees"}</span>
    {#if onscan}
      <span class="head-acts"><button type="button" class="btn sm" data-testid="worktree-scan" disabled={scanning} onclick={scan}>{scanning ? "Scanning…" : "Rescan folders"}</button></span>
    {/if}
  </header>
  {#if worktrees.length > 0}
    <div class="controls">
      <input class="filter" type="search" placeholder="Filter worktrees" aria-label="Filter worktrees" bind:value={filter} />
      <Select label="Show" bind:value={show} options={TREE_SHOW} onchange={(v) => remember("octoloco.worktrees.show", v)} />
      <Select label="Sort by" bind:value={sort} options={TREE_SORT} onchange={(v) => remember("octoloco.worktrees.sort", v)} />
    </div>
  {/if}
  {#if scanNote}<p class="empty" role="status" data-testid="worktree-scan-note">{scanNote}</p>{/if}

  {#if closed.length > 0}
    <div class="cleanup" data-testid="worktree-cleanup">
      {#if askClean}
        <span role="alert" class="ask">Remove {closed.length} {closed.length === 1 ? "worktree" : "worktrees"} of merged or closed PRs? Ones with uncommitted changes are kept.</span>
        <button type="button" class="btn sm danger" disabled={busy} data-testid="worktree-cleanup-confirm" onclick={cleanClosed}>Confirm clean up</button>
        <button type="button" class="btn sm" onclick={() => (askClean = false)}>Keep</button>
      {:else}
        <span>{closed.length} {closed.length === 1 ? "worktree belongs" : "worktrees belong"} to merged or closed PRs.</span>
        <button type="button" class="btn sm" data-testid="worktree-cleanup-ask" onclick={() => (askClean = true)}>Clean up…</button>
      {/if}
    </div>
  {/if}

  {#if worktrees.length === 0}
    <EmptyState icon="worktree" title="No worktrees yet" testid="worktrees-empty" body="A worktree is a second folder of a repo with one PR checked out, so you can try it without touching your own work. Select a PR in the inbox and press w to open one. Worktrees you made yourself show up here too, once their repo is cloned where Octoloco looks.">
      {#if onOpenRepos}<button type="button" class="btn primary" onclick={() => onOpenRepos()}>Clone a repo</button>{/if}
    </EmptyState>
  {:else}
    <ul data-testid="worktree-list">
      {#each shown as wt (wt.id)}
        <li data-testid="worktree-row">
          <span class="ic"><Icon name="worktree" size={15} /></span>
          <span class="what">
            <code title={wt.path}>{relToRoot(wt.path, root)}</code>
            <span class="branch">{wt.repo ? `${wt.repo} · ` : ""}{wt.branch || "no branch (detached)"}</span>
          </span>
          <span class="tags">
            {#if wt.pr_closed}<span class="pill" data-testid="worktree-closed">PR merged or closed</span>{/if}
            {#if wt.managed === false}<span class="pill own" title="Octoloco did not make this one, so it will not remove it." data-testid="worktree-own">Made by you</span>{/if}
          </span>
          <span class="acts">
            {#if pending === wt.path}
              <span role="alert" class="ask">Remove {wt.path}?</span>
              <button type="button" class="btn sm danger" disabled={busy} onclick={() => confirmRemove(wt.path)}>Confirm remove</button>
              <button type="button" class="btn sm" onclick={() => (pending = null)}>Keep</button>
            {:else}
              {#if onlaunch}
                <button type="button" class="btn sm" data-testid="worktree-editor" onclick={() => onlaunch(wt.path, "editor")}>Editor</button>
                <button type="button" class="btn sm" data-testid="worktree-terminal" onclick={() => onlaunch(wt.path, "terminal")}>Terminal</button>
              {/if}
              {#if wt.managed !== false}
                <button type="button" class="btn sm" onclick={() => (pending = wt.path)}>Remove</button>
              {/if}
            {/if}
          </span>
        </li>
      {/each}
    </ul>
    {#if shown.length === 0}<p class="empty">No worktree matches{filter.trim() ? ` "${filter.trim()}"` : ""}.</p>{/if}
  {/if}

  {#if message}
    <p role="status">{message}</p>
  {/if}
</section>

<style>
  .worktree-manager { padding: var(--s-5) var(--s-7); font: var(--t-body); color: var(--text); max-width: 960px; }
  .head { display: flex; flex-wrap: wrap; align-items: baseline; gap: var(--s-2) var(--s-3); margin-bottom: var(--s-3); }
  .head-acts { margin-left: auto; display: inline-flex; flex-wrap: wrap; gap: var(--s-2); }
  h2 { margin: 0; font: var(--t-count); font-size: 44px; line-height: 1.1; letter-spacing: -0.02em; }
  .sub { color: var(--muted); }
  .controls { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s-2); margin-bottom: var(--s-4); }
  .filter { height: 30px; width: 220px; padding: 0 var(--s-3); border: 1px solid var(--border-2); border-radius: var(--r-md); background: var(--surface); color: var(--text); font: var(--t-body); }
  .cleanup { display: flex; align-items: center; gap: var(--s-3); margin-bottom: var(--s-4); padding: var(--s-3) var(--s-4); border: 1px solid var(--border); border-radius: var(--r-lg); background: var(--surface); }
  .empty { color: var(--muted); }
  ul { margin: 0; padding: 0; list-style: none; border: 1px solid var(--border); border-radius: var(--r-lg); background: var(--surface); overflow: hidden; }
  ul:empty { display: none; }
  li { display: grid; grid-template-columns: 28px minmax(0, 1fr) auto auto; align-items: center; gap: var(--s-3); padding: var(--s-3) var(--s-4); border-top: 1px solid var(--border); }
  li:first-child { border-top: 0; }
  .tags { display: inline-flex; gap: var(--s-1); }
  .ic { color: var(--muted); display: inline-flex; }
  .what { display: flex; flex-direction: column; gap: var(--s-0_5); min-width: 0; }
  code { font: var(--t-mono); color: var(--text); overflow-wrap: anywhere; }
  .branch { font: var(--t-mono); color: var(--muted); }
  .pill { flex: none; padding: 2px var(--s-2); border-radius: var(--r-sm); background: var(--wait-bg); color: var(--wait-fg); font: var(--t-chip); font-weight: 500; white-space: nowrap; }
  .acts { display: inline-flex; align-items: center; gap: var(--s-2); }
  .pill.own { background: var(--neutral-bg); color: var(--neutral-fg); }
  .ask { color: var(--attn-fg); font-weight: 500; }
  .btn.danger { border-color: var(--danger); background: var(--fail-bg); color: var(--fail-fg); }
  [role="status"] { margin-top: var(--s-3); color: var(--text-2); }
</style>
