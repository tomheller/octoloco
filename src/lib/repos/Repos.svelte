<script lang="ts">
  // The Repos view: every repo of the enabled orgs (not only those with open
  // PRs) with its clone state. Clone puts a repo at <code root>/<org>/<repo>;
  // worktrees then sit next to it as <repo>.worktrees/pr-<n>. Progress comes
  // from repos://clone; Cancel removes the half-made folder.
  import { onMount } from "svelte";
  import type { Api } from "../api";
  import type { RepoCloneProgress_Deserialize, RepoCommandError, RepoInfo_Serialize } from "../bindings";
  import Icon from "../shell/Icon.svelte";
  import { describeScan } from "./scanNote";
  import type { AccountInfo, RepoOrg, ScanSummary } from "../bindings";
  import EmptyState from "../ui/EmptyState.svelte";
  import { orgsErrorMessage } from "../orgs/picker";
  import Select from "../ui/Select.svelte";
  import { recall, remember, REPO_SHOW, REPO_SORT, showRepo, sortRepos } from "./listing";
  import { catalogReason, namesOf } from "./orgNotes";
  import { batchAdvice, clearFailure, cloneFailures, isFailure, MESSAGES, recordFailure, cloneRunning, httpsMightHelp, stopsBatch } from "./failures";

  let {
    api,
    onchange = () => {},
    onPickOrgs = undefined,
    rescan = undefined,
    accounts = [],
    onOpenSettings = undefined,
    onmap = undefined,
  }: {
    api: Pick<Api, "listRepos" | "cloneRepo" | "cancelCloneRepo" | "onRepoClone" | "listRepoOrgs" | "refreshRepoCatalog" | "onRepoCatalog">;
    /** Called after a repo's clone state changed (the inbox re-reads its local paths). */
    onchange?: () => void;
    /** Opens the org picker; the empty state offers it when given. */
    onPickOrgs?: () => void;
    /** Looks for clones already on disk (and forgets deleted ones); the list reloads after it. */
    rescan?: () => Promise<Partial<ScanSummary> | unknown>;
    /** The gh accounts; one that is signed in but not synced is named, because its orgs are missing here. */
    accounts?: AccountInfo[];
    onOpenSettings?: () => void;
    /** Opens a repo's branch map (U77). */
    onmap?: (repo: RepoInfo_Serialize) => void;
  } = $props();

  type Row = RepoInfo_Serialize;
  let repos = $state<Row[] | null>(null);
  let failed = $state(false);
  let filter = $state("");
  let show = $state(recall("octoloco.repos.show", REPO_SHOW));
  let sort = $state(recall("octoloco.repos.sort", REPO_SORT));
  /** A search or a "show" choice: only what matches is listed. */
  const narrowed = $derived(filter.trim() !== "" || show !== "all");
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

  /** Every stored org and where its repo list stands; null until read. */
  let known = $state<RepoOrg[] | null>(null);
  async function loadKnown() {
    const r = await api.listRepoOrgs();
    if ("ok" in r) known = r.ok;
    else known ??= [];
  }
  const refreshing = $derived((known ?? []).some((o) => o.enabled && o.status === "Loading"));
  const statusOf = $derived(new Map((known ?? []).map((o) => [o.login.toLowerCase(), o])));
  const enabledOrgs = $derived((known ?? []).filter((o) => o.enabled));
  const offOrgs = $derived((known ?? []).filter((o) => !o.enabled).map((o) => o.login));
  const failedAccounts = $derived(accounts.filter((a) => a.error));
  const offAccounts = $derived(accounts.filter((a) => a.signed_in && !a.active && !a.enabled).map((a) => a.login));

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
      if (explain) scanNote = describeScan(res as Partial<ScanSummary> | undefined, codeRoot || "the code folder", total);
    } catch {
      /* the list from before stays */
    } finally {
      scanning = false;
    }
  }

  onMount(() => {
    void loadKnown();
    void load().then(() => sync(true));
    // Orgs whose list was never read, or failed a while ago, are read now.
    void api.refreshRepoCatalog(false);
    // Cloning, moving or deleting a folder outside the app shows up on return.
    const onFocus = () => void sync();
    window.addEventListener("focus", onFocus);
    let un: (() => void) | undefined;
    let gone = false;
    void api.onRepoClone((p: RepoCloneProgress_Deserialize) => {
      if (p.step === "Line" && p.line) $cloneRunning[p.repo_id] = p.line;
    }).then((u) => (gone ? u() : (un = u)));
    let unCatalog: (() => void) | undefined;
    void api.onRepoCatalog((e) => {
      const stored = e.status === "Loaded" ? load() : Promise.resolve();
      // New repos may be cloned already: look on disk once the last org is in.
      void Promise.all([loadKnown(), stored]).then(() => {
        if (e.status !== "Loading" && !refreshing) void sync(true);
      });
    }).then((u) => (gone ? u() : (unCatalog = u)));
    return () => {
      gone = true;
      window.removeEventListener("focus", onFocus);
      un?.();
      unCatalog?.();
    };
  });

  const visible = $derived.by(() => {
    const q = filter.trim().toLowerCase();
    return sortRepos(
      (repos ?? []).filter((r) => showRepo(r, show) && (q === "" || r.full_name.toLowerCase().includes(q))),
      sort,
    );
  });
  const orgs = $derived.by(() => {
    const m = new Map<string, Row[]>();
    // Every enabled org has its place, with or without repos; a filter shows only matches.
    if (!narrowed) for (const o of enabledOrgs) m.set(o.login, []);
    for (const r of visible) m.set(r.org, [...(m.get(r.org) ?? []), r]);
    // Orgs stay in name order whatever their repos are sorted by.
    return [...m].sort(([a], [b]) => a.localeCompare(b, undefined, { sensitivity: "base" }));
  });
  const cloneable = (rs: Row[]) => rs.filter((r) => !r.local_path && !r.is_archived && $cloneRunning[r.repo_id] === undefined);

  /** Clones one repo; resolves to the failure code, or null when it worked or was cancelled. */
  async function clone(r: Row, ssh = true): Promise<RepoCommandError | "Unknown" | null> {
    if ($cloneRunning[r.repo_id] !== undefined) return null;
    $cloneRunning[r.repo_id] = "Starting…";
    clearFailure(r.repo_id);
    const res = await api.cloneRepo(r.repo_id, ssh);
    const { [r.repo_id]: _done, ...rest } = $cloneRunning;
    $cloneRunning = rest;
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
    <span class="head-acts">
      <button type="button" class="link" data-testid="repos-refresh" disabled={refreshing} onclick={() => api.refreshRepoCatalog(true)}>{refreshing ? "Refreshing…" : "Refresh from GitHub"}</button>
      {#if rescan}
        <button type="button" class="link" data-testid="repos-rescan" disabled={scanning} onclick={() => sync(true, true)}>{scanning ? "Scanning…" : "Rescan folders"}</button>
      {/if}
    </span>
  </div>
  <div class="controls">
    <input class="filter" type="search" placeholder="Filter repos" aria-label="Filter repos" bind:value={filter} />
    <Select label="Show" bind:value={show} options={REPO_SHOW} onchange={(v) => remember("octoloco.repos.show", v)} />
    <Select label="Sort by" bind:value={sort} options={REPO_SORT} onchange={(v) => remember("octoloco.repos.sort", v)} />
    {#if orgs.length > 1 && !searching}
      <span class="fold">
        <button type="button" class="link" onclick={() => setAll(true)} disabled={collapsed.length === 0}>Expand all</button>
        <button type="button" class="link" onclick={() => setAll(false)} disabled={orgs.every(([o]) => collapsed.includes(o))}>Collapse all</button>
      </span>
    {/if}
  </div>

  {#if failed}
    <p role="alert" class="fail">Repos could not be read.</p>
  {:else if repos === null || (total === 0 && known === null)}
    <p class="muted">Loading repos…</p>
  {:else if total === 0 && enabledOrgs.length === 0}
    <EmptyState icon="folder" title="No repos yet" testid="repos-empty" body="This page lists every repo of the orgs you turn on, cloned or not, so you can clone them in one go and open PRs in a worktree. Turn on an org to fill it; your own account counts too.">
      {#if onPickOrgs}<button type="button" class="primary" onclick={() => onPickOrgs()}>Choose orgs</button>{/if}
    </EmptyState>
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
      {@const st = statusOf.get(org.toLowerCase())}
      {@const whole = (repos ?? []).filter((r) => r.org === org)}
      <div class="org" data-testid="repos-org" data-org={org}>
        <div class="org-h">
          <button type="button" class="fold-btn" aria-expanded={isOpen(org)} aria-controls={`repos-${org}`} disabled={searching} onclick={() => toggleOrg(org)}>
            <span class="chev" class:open={isOpen(org)} aria-hidden="true"><Icon name="chevron" size={12} /></span>
            <h3>{org}</h3>
          </button>
          <span class="sub">{#if whole.length > 0}{whole.filter((r) => r.local_path).length} of {whole.length} cloned{/if}{#if st?.status === "Loading" && rs.length > 0} · refreshing…{/if}</span>
          {#if todo > 0}
            <button type="button" class="ghost" disabled={allRunning !== null} onclick={() => cloneAll(org, rs)}>
              {allRunning === org ? "Cloning…" : `Clone all (${todo})`}
            </button>
          {/if}
        </div>
        {#if st?.status === "Failed"}
          <p class="org-note fail" role="alert" data-testid="org-failed">
            {rs.length > 0 ? "This list may be out of date." : "Its repos could not be read."} {catalogReason(st.error)}
            <button type="button" onclick={() => api.refreshRepoCatalog(true)}>Try again</button>
          </p>
        {:else if rs.length === 0}
          <p class="org-note" data-testid="org-empty">
            {#if st?.status === "Loading"}Reading its repos from GitHub…
            {:else if st?.status === "Loaded"}GitHub lists no repos here that this account can see.
            {:else}Its repos have not been read from GitHub yet. <button type="button" onclick={() => api.refreshRepoCatalog(true)}>Read now</button>{/if}
          </p>
        {/if}
        {#if isOpen(org) && rs.length > 0}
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
                {:else if $cloneRunning[r.repo_id] !== undefined}
                  <span class="prog" data-testid="clone-progress">{$cloneRunning[r.repo_id]}</span>
                {:else if $cloneFailures[r.repo_id]}
                  <span class="err" role="alert">{MESSAGES[$cloneFailures[r.repo_id]]}</span>
                  <code class="path">git clone git@github.com:{r.full_name}.git {r.clone_target}</code>
                {:else}
                  <code class="path dim">{r.clone_target}</code>
                {/if}
              </span>
              <span class="acts">
                {#if onmap && (r.local_path || r.open_prs > 0)}
                  <button type="button" aria-label={`Branch map of ${r.full_name}`} title="Your PRs and branches along {r.default_branch ?? "the default branch"}" onclick={() => onmap(r)}>Branch map</button>
                {/if}
                {#if r.local_path}
                  <span class="state ok"><Icon name="check" size={13} />Cloned</span>
                {:else if $cloneRunning[r.repo_id] !== undefined}
                  <button type="button" onclick={() => cancelOne(r)}>Cancel</button>
                {:else if $cloneFailures[r.repo_id]}
                  <button type="button" aria-label={`Retry ${r.full_name}`} onclick={() => clone(r)}>Retry</button>
                  {#if httpsMightHelp($cloneFailures[r.repo_id])}
                    <button type="button" aria-label={`Retry ${r.full_name} over HTTPS`} onclick={() => clone(r, false)}>Try HTTPS</button>
                  {/if}
                {:else}
                  <button type="button" aria-label={`Clone ${r.full_name}`} onclick={() => clone(r)}>Clone</button>
                {/if}
              </span>
            </li>
          {/each}
        </ul>
        {/if}
      </div>
    {:else}
      <p class="muted" data-testid="repos-no-match">
        No repo matches{filter.trim() ? ` "${filter.trim()}"` : ""}.{show === "contributed" ? " GitHub lists only recent contributions; Refresh from GitHub reads them again." : ""}
      </p>
    {/each}
  {/if}
  {#if repos !== null && !searching && (failedAccounts.length > 0 || offAccounts.length > 0 || (offOrgs.length > 0 && enabledOrgs.length > 0))}
    <div class="off" data-testid="repos-off">
      {#if offOrgs.length > 0 && enabledOrgs.length > 0}
        <p>Turned off, so not listed: {namesOf(offOrgs)}. {#if onPickOrgs}<button type="button" onclick={() => onPickOrgs()}>Choose orgs</button>{/if}</p>
      {/if}
      {#each failedAccounts as a (a.login)}
        <p class="fail" role="alert" data-testid="account-failed">{a.login}'s orgs could not be read, so some may be missing. {orgsErrorMessage(a.error)}</p>
      {/each}
      {#if offAccounts.length > 0}
        <p>Signed in to gh but not synced, so {offAccounts.length === 1 ? "its" : "their"} orgs are missing: {namesOf(offAccounts)}. {#if onOpenSettings}<button type="button" onclick={() => onOpenSettings()}>Open settings</button>{/if}</p>
      {/if}
    </div>
  {/if}
</section>

<style>
  .repos { padding: var(--s-5) var(--s-7); font: var(--t-body); color: var(--text); max-width: 960px; overflow: auto; }
  .head { display: flex; flex-wrap: wrap; align-items: baseline; gap: var(--s-2) var(--s-3); margin-bottom: var(--s-3); }
  .head-acts { margin-left: auto; display: inline-flex; flex-wrap: wrap; gap: var(--s-2); }
  h2 { margin: 0; font: var(--t-count); font-size: 44px; line-height: 1.1; letter-spacing: -0.02em; }
  .sub, .muted { color: var(--muted); }
  .controls { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s-2); margin-bottom: var(--s-4); }
  .filter { height: 30px; padding: 0 var(--s-3); border: 1px solid var(--border-2); border-radius: var(--r-md); background: var(--surface); color: var(--text); font: var(--t-body); min-width: 220px; }
  .org { margin-bottom: var(--s-5); }
  .org-h { display: flex; align-items: baseline; gap: var(--s-3); margin-bottom: var(--s-2); }
  h3 { margin: 0; font: var(--t-heading); }
  .fold-btn { display: inline-flex; align-items: center; gap: var(--s-2); height: auto; padding: 0; border: 0; background: none; color: var(--text); cursor: pointer; }
  .fold-btn:disabled { opacity: 1; cursor: default; }
  .chev { display: inline-flex; color: var(--muted); transition: transform 0.12s; }
  .chev.open { transform: rotate(90deg); }
  .fold { margin-left: auto; display: inline-flex; gap: var(--s-3); }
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
  .org-note { display: flex; align-items: center; gap: var(--s-3); margin: 0 0 var(--s-2); color: var(--muted); }
  .org-note.fail { color: var(--fail-fg); }
  .off { margin-top: var(--s-5); padding-top: var(--s-3); border-top: 1px solid var(--border); color: var(--text-2); }
  .off p { margin: 0 0 var(--s-2); }
  .off button { margin-left: var(--s-2); }
  .fail { color: var(--fail-fg); }
  .stop { margin: 0 0 var(--s-3); padding: var(--s-3) var(--s-4); border-radius: var(--r-lg); background: var(--attn-bg); color: var(--attn-fg); font-weight: 500; }
  .failed-bar { display: flex; align-items: center; gap: var(--s-2); margin-bottom: var(--s-3); padding: var(--s-2) var(--s-3); border-radius: var(--r-lg); background: var(--fail-bg); color: var(--fail-fg); }
  .failed-bar span { margin-right: auto; font-weight: 500; }
</style>
