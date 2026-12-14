<script lang="ts">
  // The Repos view: every repo of the enabled orgs (not only those with open
  // PRs) with its clone state. Clone puts a repo at <code root>/<org>/<repo>;
  // worktrees then sit next to it as <repo>.worktrees/pr-<n>. Progress comes
  // from repos://clone; Cancel removes the half-made folder.
  import { onMount } from "svelte";
  import type { Api } from "../api";
  import type { RepoCloneProgress_Deserialize, RepoCommandError, RepoInfo_Serialize } from "../bindings";
  import Icon from "../shell/Icon.svelte";

  let {
    api,
    onchange = () => {},
  }: {
    api: Pick<Api, "listRepos" | "cloneRepo" | "cancelCloneRepo" | "onRepoClone">;
    /** Called after a repo's clone state changed (the inbox re-reads its local paths). */
    onchange?: () => void;
  } = $props();

  type Row = RepoInfo_Serialize;
  let repos = $state<Row[] | null>(null);
  let failed = $state(false);
  let filter = $state("");
  /** repo_id -> last progress line, while a clone runs. */
  let running = $state<Record<number, string>>({});
  let errors = $state<Record<number, string>>({});
  let allRunning = $state<string | null>(null);
  let cancelAll = false;

  const MESSAGES: Record<RepoCommandError | "Unknown", string> = {
    UnknownRepo: "This repo is no longer known. Sync and try again.",
    InvalidName: "The repo name cannot be used as a folder.",
    InvalidRoot: "The code root in Settings is not a usable folder.",
    Exists: "Something is already at the clone folder.",
    Cancelled: "Cancelled.",
    GitMissing: "git is not installed.",
    CloneFailed: "git could not clone it. Check access, or run the command below in a terminal.",
    Database: "The clone could not be recorded.",
    Unknown: "The clone failed.",
  };

  async function load() {
    const r = await api.listRepos();
    if ("ok" in r) {
      repos = r.ok;
      failed = false;
    } else failed = true;
  }

  onMount(() => {
    void load();
    let un: (() => void) | undefined;
    let gone = false;
    void api.onRepoClone((p: RepoCloneProgress_Deserialize) => {
      if (p.step === "Line" && p.line) running[p.repo_id] = p.line;
    }).then((u) => (gone ? u() : (un = u)));
    return () => {
      gone = true;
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

  async function clone(r: Row): Promise<boolean> {
    if (running[r.repo_id] !== undefined) return false;
    running[r.repo_id] = "Starting…";
    delete errors[r.repo_id];
    const res = await api.cloneRepo(r.repo_id);
    delete running[r.repo_id];
    if ("ok" in res) {
      r.local_path = res.ok;
      onchange();
      return true;
    }
    if (res.error !== "Cancelled") errors[r.repo_id] = MESSAGES[res.error] ?? MESSAGES.Unknown;
    return false;
  }

  async function cloneAll(org: string, rs: Row[]) {
    allRunning = org;
    cancelAll = false;
    for (const r of cloneable(rs)) {
      if (cancelAll) break;
      await clone(r);
    }
    allRunning = null;
  }

  function cancelOne(r: Row) {
    cancelAll = true;
    void api.cancelCloneRepo(r.repo_id);
  }

  const total = $derived(repos?.length ?? 0);
  const cloned = $derived((repos ?? []).filter((r) => r.local_path).length);
</script>

<section class="repos" aria-labelledby="repos-title" data-testid="repos">
  <div class="head">
    <h2 id="repos-title">Repos</h2>
    <span class="sub" data-testid="repos-count">{cloned} of {total} cloned</span>
    <input class="filter" type="search" placeholder="Filter repos" aria-label="Filter repos" bind:value={filter} />
  </div>

  {#if failed}
    <p role="alert" class="fail">Repos could not be read.</p>
  {:else if repos === null}
    <p class="muted">Loading repos…</p>
  {:else if total === 0}
    <p class="muted" data-testid="repos-empty">No repos yet. They appear after the first sync of an enabled org.</p>
  {:else}
    {#each orgs as [org, rs] (org)}
      {@const todo = cloneable(rs).length}
      <div class="org" data-testid="repos-org" data-org={org}>
        <div class="org-h">
          <h3>{org}</h3>
          <span class="sub">{rs.filter((r) => r.local_path).length} of {rs.length} cloned</span>
          {#if todo > 0}
            <button type="button" class="ghost" disabled={allRunning !== null} onclick={() => cloneAll(org, rs)}>
              {allRunning === org ? "Cloning…" : `Clone all (${todo})`}
            </button>
          {/if}
        </div>
        <ul>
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
                {:else if errors[r.repo_id]}
                  <span class="err" role="alert">{errors[r.repo_id]}</span>
                  <code class="path">gh repo clone {r.full_name} {r.clone_target}</code>
                {:else}
                  <code class="path dim">{r.clone_target}</code>
                {/if}
              </span>
              <span class="acts">
                {#if r.local_path}
                  <span class="state ok"><Icon name="check" size={13} />Cloned</span>
                {:else if running[r.repo_id] !== undefined}
                  <button type="button" onclick={() => cancelOne(r)}>Cancel</button>
                {:else}
                  <button type="button" class="primary" aria-label={`Clone ${r.full_name}`} onclick={() => clone(r)}>Clone</button>
                {/if}
              </span>
            </li>
          {/each}
        </ul>
      </div>
    {/each}
  {/if}
</section>

<style>
  .repos { padding: var(--s-5) var(--s-7); font: var(--t-body); color: var(--text); max-width: 960px; overflow: auto; }
  .head { display: flex; align-items: baseline; gap: var(--s-3); margin-bottom: var(--s-4); }
  h2 { margin: 0; font: var(--t-title); }
  .sub, .muted { color: var(--muted); }
  .filter { margin-left: auto; height: 30px; padding: 0 var(--s-3); border: 1px solid var(--border-2); border-radius: var(--r-md); background: var(--surface); color: var(--text); font: var(--t-body); min-width: 220px; }
  .org { margin-bottom: var(--s-5); }
  .org-h { display: flex; align-items: baseline; gap: var(--s-3); margin-bottom: var(--s-2); }
  h3 { margin: 0; font: var(--t-heading); }
  ul { margin: 0; padding: 0; list-style: none; border: 1px solid var(--border); border-radius: var(--r-lg); background: var(--surface); overflow: hidden; }
  li { display: grid; grid-template-columns: 28px minmax(0, 1fr) auto; align-items: center; gap: var(--s-3); padding: var(--s-3) var(--s-4); border-top: 1px solid var(--border); }
  li:first-child { border-top: 0; }
  .ic { color: var(--muted); display: inline-flex; }
  .what { display: flex; flex-direction: column; gap: var(--s-0_5); min-width: 0; }
  .name { font-weight: 500; display: inline-flex; align-items: center; gap: var(--s-2); }
  .tag { font: var(--t-label); padding: 1px 6px; border-radius: var(--r-pill); background: var(--neutral-bg); color: var(--neutral-fg); }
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
  .fail { color: var(--fail-fg); }
</style>
