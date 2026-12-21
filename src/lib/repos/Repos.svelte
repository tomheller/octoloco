<script lang="ts">
  // The Repos view: every repo of the enabled orgs (not only those with open
  // PRs) with its clone state. Clone puts a repo at <code root>/<org>/<repo>;
  // worktrees then sit next to it as <repo>.worktrees/pr-<n>. Progress comes
  // from repos://clone; Cancel removes the half-made folder.
  import { onMount } from "svelte";
  import type { Api } from "../api";
  import type { RepoCloneProgress_Deserialize, RepoCommandError, RepoInfo_Serialize } from "../bindings";
  import Icon from "../shell/Icon.svelte";
  import { batchAdvice, clearFailure, cloneFailures, isFailure, MESSAGES, recordFailure, httpsMightHelp, stopsBatch } from "./failures";

  let {
    api,
    onchange = () => {},
    onPickOrgs = undefined,
    rescan = undefined,
  }: {
    api: Pick<Api, "listRepos" | "cloneRepo" | "cancelCloneRepo" | "onRepoClone">;
    /** Called after a repo's clone state changed (the inbox re-reads its local paths). */
    onchange?: () => void;
    /** Opens the org picker; the empty state offers it when given. */
    onPickOrgs?: () => void;
    /** Looks for clones already on disk (and forgets deleted ones); the list reloads after it. */
    rescan?: () => Promise<unknown>;
  } = $props();

  type Row = RepoInfo_Serialize;
  let repos = $state<Row[] | null>(null);
  let failed = $state(false);
  let filter = $state("");
  /** repo_id -> last progress line, while a clone runs. */
  let running = $state<Record<number, string>>({});
  let batchStopped = $state<string | null>(null);
  let allRunning = $state<string | null>(null);
  let cancelAll = false;

  // Orgs can be folded away, and stay that way between visits. A filter shows
  // every match, folded or not, so a search never hides its own results.
  const COLLAPSED_KEY = "octoloco.repos.collapsed";
  function readCollapsed(): string[] {
    try {
      const v = JSON.parse(localStorage.getItem(COLLAPSED_KEY) ?? "[]");
      return Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : [];
    } catch {
      return [];
    }
  }
  let collapsed = $state<string[]>(readCollapsed());
  function saveCollapsed() {
    try {
      localStorage.setItem(COLLAPSED_KEY, JSON.stringify(collapsed));
    } catch {
      // storage unavailable: folding lasts until the view closes
    }
  }
  const searching = $derived(filter.trim() !== "");
  const isOpen = (org: string) => searching || !collapsed.includes(org);
  function toggleOrg(org: string) {
    collapsed = collapsed.includes(org) ? collapsed.filter((o) => o !== org) : [...collapsed, org];
    saveCollapsed();
  }
  function setAll(open: boolean) {
    collapsed = open ? [] : orgs.map(([o]) => o);
    saveCollapsed();
  }

  async function load() {
    const r = await api.listRepos();
    if ("ok" in r) {
      repos = r.ok;
      failed = false;
    } else failed = true;
  }

  let scanning = $state(false);
  let lastScan = 0;
  /** What the last manual scan covered, so a miss can be traced to the folder it looked in. */
  let scanNote = $state<string | null>(null);
  /** The code root the app clones into and looks in, read off a repo's clone target. */
  const codeRoot = $derived.by(() => {
    const r = repos?.[0];
    return r ? r.clone_target.slice(0, Math.max(0, r.clone_target.length - r.org.length - r.name.length - 2)) : "";
  });
  /** Matches the folders on disk to the repos, then re-reads the list. Quiet: a failed scan leaves the list as it was. */
  async function sync(force = false, explain = false) {
    if (!rescan || scanning) return;
    if (!force && Date.now() - lastScan < 30_000) return;
    scanning = true;
    lastScan = Date.now();
    try {
      const res = await rescan();
      await load();
      if (explain) {
        const n = (res as { matched?: number } | undefined)?.matched;
        scanNote = `Looked in ${codeRoot || "the code folder"} and your clone folders${typeof n === "number" ? `: ${n} of ${total} repos found on disk` : ""}.`;
      }
    } catch {
      /* the list from before stays */
    } finally {
      scanning = false;
    }
  }

  onMount(() => {
    void load().then(() => sync(true));
    // Cloning, moving or deleting a folder outside the app shows up on return.
    const onFocus = () => void sync();
    window.addEventListener("focus", onFocus);
    let un: (() => void) | undefined;
    let gone = false;
    void api.onRepoClone((p: RepoCloneProgress_Deserialize) => {
      if (p.step === "Line" && p.line) running[p.repo_id] = p.line;
    }).then((u) => (gone ? u() : (un = u)));
    return () => {
      gone = true;
      window.removeEventListener("focus", onFocus);
      un?.();
    };
  });

  const visible = $derived.by(() => {
    const q = filter.trim().toLowerCase();
    return (repos ?? []).filter((r) => q === "" || r.full_name.toLowerCase().includes(q));
  });
  const orgs = $derived.by(() => {
    const m = new Map<string, Row[]>();
    for (const r of visible) m.set(r.org, [...(m.get(r.org) ?? []), r]);
    return [...m];
  });
  const cloneable = (rs: Row[]) => rs.filter((r) => !r.local_path && !r.is_archived && running[r.repo_id] === undefined);

  /** Clones one repo; resolves to the failure code, or null when it worked or was cancelled. */
  async function clone(r: Row, ssh = true): Promise<RepoCommandError | "Unknown" | null> {
    if (running[r.repo_id] !== undefined) return null;
    running[r.repo_id] = "Starting…";
    clearFailure(r.repo_id);
    const res = await api.cloneRepo(r.repo_id, ssh);
    delete running[r.repo_id];
    if ("ok" in res) {
      r.local_path = res.ok;
      onchange();
      return null;
    }
    if (!isFailure(res.error)) return null;
    recordFailure(r.repo_id, res.error);
    return res.error;
  }

  async function cloneAll(org: string, rs: Row[]) {
    allRunning = org;
    cancelAll = false;
    batchStopped = null;
    for (const r of cloneable(rs)) {
      if (cancelAll) break;
      const failed = await clone(r);
      // Missing credentials or a full disk fail every repo alike: stop and say what to do.
      if (failed && stopsBatch(failed)) {
        batchStopped = batchAdvice(failed);
        break;
      }
    }
    allRunning = null;
  }

  function cancelOne(r: Row) {
    cancelAll = true;
    void api.cancelCloneRepo(r.repo_id);
  }

  /** Retry every repo that failed, over HTTPS when `ssh` is false. */
  async function retryFailed(ssh: boolean) {
    batchStopped = null;
    const failed = (repos ?? []).filter((r) => !r.local_path && $cloneFailures[r.repo_id] !== undefined);
    allRunning = "retry";
    cancelAll = false;
    for (const r of failed) {
      if (cancelAll) break;
      const f = await clone(r, ssh);
      if (f && stopsBatch(f)) {
        batchStopped = batchAdvice(f);
        break;
      }
    }
    allRunning = null;
  }
  const failedCount = $derived((repos ?? []).filter((r) => !r.local_path && $cloneFailures[r.repo_id] !== undefined).length);

  const total = $derived(repos?.length ?? 0);
  const cloned = $derived((repos ?? []).filter((r) => r.local_path).length);
</script>

<section class="repos" aria-labelledby="repos-title" data-testid="repos">
  <div class="head">
    <h2 id="repos-title">Repos</h2>
    <span class="sub" data-testid="repos-count">{cloned} of {total} cloned</span>
    {#if orgs.length > 1 && !searching}
      <span class="fold">
        <button type="button" class="link" onclick={() => setAll(true)} disabled={collapsed.length === 0}>Expand all</button>
        <button type="button" class="link" onclick={() => setAll(false)} disabled={orgs.every(([o]) => collapsed.includes(o))}>Collapse all</button>
      </span>
    {/if}
    {#if rescan}
      <button type="button" class="link" data-testid="repos-rescan" disabled={scanning} onclick={() => sync(true, true)}>{scanning ? "Scanning…" : "Rescan folders"}</button>
    {/if}
    <input class="filter" type="search" placeholder="Filter repos" aria-label="Filter repos" bind:value={filter} />
  </div>

  {#if failed}
    <p role="alert" class="fail">Repos could not be read.</p>
  {:else if repos === null}
    <p class="muted">Loading repos…</p>
  {:else if total === 0}
    <div class="empty" data-testid="repos-empty">
      <span class="badge" aria-hidden="true"><Icon name="folder" size={26} /></span>
      <strong>No repos yet</strong>
      <span class="body">Every repo of the orgs you enable shows up here after the first sync, cloned or not, so you can clone them in one go. Your own account counts too.</span>
      {#if onPickOrgs}<button type="button" class="primary" onclick={() => onPickOrgs()}>Choose orgs</button>{/if}
    </div>
  {:else}
    {#if scanNote}
      <p class="muted" data-testid="repos-scan-note">{scanNote}</p>
    {/if}
    {#if batchStopped}
      <p class="stop" role="alert" data-testid="batch-stopped">{batchStopped}</p>
    {/if}
    {#if failedCount > 0}
      <div class="failed-bar" data-testid="failed-bar">
        <span>{failedCount} clone{failedCount === 1 ? "" : "s"} failed.</span>
        <button type="button" disabled={allRunning !== null} onclick={() => retryFailed(true)}>Retry failed</button>
        <button type="button" disabled={allRunning !== null} onclick={() => retryFailed(false)}>Retry failed over HTTPS</button>
      </div>
    {/if}
    {#each orgs as [org, rs] (org)}
      {@const todo = cloneable(rs).length}
      <div class="org" data-testid="repos-org" data-org={org}>
        <div class="org-h">
          <button type="button" class="fold-btn" aria-expanded={isOpen(org)} aria-controls={`repos-${org}`} disabled={searching} onclick={() => toggleOrg(org)}>
            <span class="chev" class:open={isOpen(org)} aria-hidden="true"><Icon name="chevron" size={12} /></span>
            <h3>{org}</h3>
          </button>
          <span class="sub">{rs.filter((r) => r.local_path).length} of {rs.length} cloned</span>
          {#if todo > 0}
            <button type="button" class="ghost" disabled={allRunning !== null} onclick={() => cloneAll(org, rs)}>
              {allRunning === org ? "Cloning…" : `Clone all (${todo})`}
            </button>
          {/if}
        </div>
        {#if isOpen(org)}
        <ul id={`repos-${org}`}>
          {#each rs as r (r.repo_id)}
            <li data-testid="repo-row" data-repo={r.full_name}>
              <span class="ic"><Icon name="folder" size={16} /></span>
              <span class="what">
                <span class="name">{r.name}
                  {#if r.is_archived}<span class="tag">archived</span>{/if}
                  {#if r.open_prs > 0}<span class="tag pr">{r.open_prs} open PR{r.open_prs === 1 ? "" : "s"}</span>{/if}
                </span>
                {#if r.local_path}
                  <code class="path" title={r.local_path}>{r.local_path}</code>
                {:else if running[r.repo_id] !== undefined}
                  <span class="prog" data-testid="clone-progress">{running[r.repo_id]}</span>
                {:else if $cloneFailures[r.repo_id]}
                  <span class="err" role="alert">{MESSAGES[$cloneFailures[r.repo_id]]}</span>
                  <code class="path">git clone git@github.com:{r.full_name}.git {r.clone_target}</code>
                {:else}
                  <code class="path dim">{r.clone_target}</code>
                {/if}
              </span>
              <span class="acts">
                {#if r.local_path}
                  <span class="state ok"><Icon name="check" size={13} />Cloned</span>
                {:else if running[r.repo_id] !== undefined}
                  <button type="button" onclick={() => cancelOne(r)}>Cancel</button>
                {:else if $cloneFailures[r.repo_id]}
                  <button type="button" class="primary" aria-label={`Retry ${r.full_name}`} onclick={() => clone(r)}>Retry</button>
                  {#if httpsMightHelp($cloneFailures[r.repo_id])}
                    <button type="button" aria-label={`Retry ${r.full_name} over HTTPS`} onclick={() => clone(r, false)}>Try HTTPS</button>
                  {/if}
                {:else}
                  <button type="button" class="primary" aria-label={`Clone ${r.full_name}`} onclick={() => clone(r)}>Clone</button>
                {/if}
              </span>
            </li>
          {/each}
        </ul>
        {/if}
      </div>
    {/each}
  {/if}
</section>

<style>
  .repos { padding: var(--s-5) var(--s-7); font: var(--t-body); color: var(--text); max-width: 960px; overflow: auto; }
  .head { display: flex; align-items: baseline; gap: var(--s-3); margin-bottom: var(--s-4); }
  h2 { margin: 0; font: var(--t-count); font-size: 44px; line-height: 1.1; letter-spacing: -0.02em; }
  .sub, .muted { color: var(--muted); }
  .filter { margin-left: auto; height: 30px; padding: 0 var(--s-3); border: 1px solid var(--border-2); border-radius: var(--r-md); background: var(--surface); color: var(--text); font: var(--t-body); min-width: 220px; }
  .org { margin-bottom: var(--s-5); }
  .org-h { display: flex; align-items: baseline; gap: var(--s-3); margin-bottom: var(--s-2); }
  h3 { margin: 0; font: var(--t-heading); }
  .fold-btn { display: inline-flex; align-items: center; gap: var(--s-2); height: auto; padding: 0; border: 0; background: none; color: var(--text); cursor: pointer; }
  .fold-btn:disabled { opacity: 1; cursor: default; }
  .chev { display: inline-flex; color: var(--muted); transition: transform 0.12s; }
  .chev.open { transform: rotate(90deg); }
  .fold { display: inline-flex; gap: var(--s-2); }
  .fold .link { height: auto; padding: 0; border: 0; background: none; color: var(--text-2); font: var(--t-chip); }
  ul { margin: 0; padding: 0; list-style: none; border: 1px solid var(--border); border-radius: var(--r-lg); background: var(--surface); overflow: hidden; }
  li { display: grid; grid-template-columns: 28px minmax(0, 1fr) auto; align-items: center; gap: var(--s-3); padding: var(--s-3) var(--s-4); border-top: 1px solid var(--border); }
  li:first-child { border-top: 0; }
  .ic { color: var(--muted); display: inline-flex; }
  .what { display: flex; flex-direction: column; gap: var(--s-0_5); min-width: 0; }
  .name { font-weight: 500; display: inline-flex; align-items: center; gap: var(--s-2); }
  .tag { white-space: nowrap; font: var(--t-label); padding: 1px 6px; border-radius: var(--r-pill); background: var(--neutral-bg); color: var(--neutral-fg); }
  .tag.pr { background: var(--needs-bg); color: var(--needs-fg); }
  .path { font: var(--t-mono); color: var(--text-2); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .path.dim { color: var(--muted); }
  .prog { font: var(--t-mono); color: var(--needs-fg); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .err { color: var(--fail-fg); }
  .acts { display: inline-flex; align-items: center; gap: var(--s-2); }
  .state.ok { display: inline-flex; align-items: center; gap: var(--s-1); color: var(--ok-fg); font: var(--t-chip); }
  button { height: 30px; padding: 0 var(--s-3); border: 1px solid var(--border-2); border-radius: var(--r-md); background: var(--surface); color: var(--text-2); font: var(--t-chip); font-weight: 500; cursor: pointer; }
  button.primary { background: var(--primary); color: var(--on-primary); border: 0; font-weight: 600; }
  button.ghost { margin-left: auto; }
  button:disabled { opacity: 0.55; cursor: default; }
  .empty { display: flex; flex-direction: column; align-items: center; gap: var(--s-2); padding: var(--s-10) var(--s-5); text-align: center; border: 1px dashed var(--border-2); border-radius: var(--r-lg); background: var(--surface); }
  .empty .badge { display: inline-flex; align-items: center; justify-content: center; width: 56px; height: 56px; border-radius: var(--r-pill); background: var(--needs-bg); color: var(--needs-fg); margin-bottom: var(--s-2); }
  .empty strong { font: var(--t-heading); }
  .empty .body { max-width: 46ch; color: var(--text-2); }
  .empty button { margin-top: var(--s-3); }
  .fail { color: var(--fail-fg); }
  .stop { margin: 0 0 var(--s-3); padding: var(--s-3) var(--s-4); border-radius: var(--r-lg); background: var(--attn-bg); color: var(--attn-fg); font-weight: 500; }
  .failed-bar { display: flex; align-items: center; gap: var(--s-2); margin-bottom: var(--s-3); padding: var(--s-2) var(--s-3); border-radius: var(--r-lg); background: var(--fail-bg); color: var(--fail-fg); }
  .failed-bar span { margin-right: auto; font-weight: 500; }
</style>
