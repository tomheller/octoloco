<script module lang="ts">
  // U32: which repos a workspace mutes, and which orgs it includes. A mute is
  // stored by the backend (repo.is_muted); the inbox view leaves a muted
  // repo's rows out, and the inbox also drops them by name right away.
  export type MuteRepo = { repo_id: number; full_name: string; muted: boolean };

  /** The rows the inbox keeps: everything except repos muted (case-insensitive). */
  export function inboxWithoutMuted<T>(
    rows: T[],
    muted: readonly string[],
    repoOf: (row: T) => string = (r) => (r as { full_name: string }).full_name,
  ): T[] {
    if (muted.length === 0) return rows;
    const off = new Set(muted.map((m) => m.toLowerCase()));
    return rows.filter((r) => !off.has(repoOf(r).toLowerCase()));
  }
</script>

<script lang="ts">
  import { onMount } from "svelte";
  import type { Api } from "../api";

  let {
    api,
    workspaceId,
    orgs = [],
    included = [],
    ontoggle = () => {},
    onmuted = () => {},
  }: {
    api: Api;
    workspaceId: number;
    orgs?: string[];
    included?: string[];
    ontoggle?: (org: string, on: boolean) => void;
    /** Reports the workspace's muted repo names whenever they are loaded or saved. */
    onmuted?: (names: string[]) => void;
  } = $props();

  let repos = $state<MuteRepo[]>([]);
  let failed = $state(false);
  /** Each repo's ignore flag: the stored one from list_workspace_repos, then what the user sets here (S16). */
  let ignored = $state<Record<number, boolean>>({});
  let ignoreFailed = $state(false);

  function report() {
    onmuted(repos.filter((r) => r.muted).map((r) => r.full_name));
  }

  async function load() {
    const r = await api.listWorkspaceRepos(workspaceId);
    if ("ok" in r) {
      repos = r.ok.map((x) => ({ repo_id: x.repo_id, full_name: x.full_name, muted: x.muted }));
      ignored = Object.fromEntries(r.ok.map((x) => [x.repo_id, x.ignored ?? false]));
      failed = false;
      report();
    } else {
      failed = true;
    }
  }

  /** Saves one repo's mute through the backend; on failure the box goes back to the stored value. */
  async function setMuted(repo: MuteRepo, box: HTMLInputElement) {
    const on = box.checked;
    const r = await api.setRepoMuted(repo.repo_id, on);
    if ("ok" in r) {
      repos = repos.map((x) => (x.repo_id === repo.repo_id ? { ...x, muted: on } : x));
      failed = false;
      report();
    } else {
      box.checked = repo.muted;
      failed = true;
    }
  }

  /** Saves one repo's ignore through set_repo_ignored; on failure the box goes back. */
  async function setIgnored(repo: MuteRepo, box: HTMLInputElement) {
    const on = box.checked;
    const r = await api.setRepoIgnored(repo.repo_id, on);
    if ("ok" in r) {
      ignored = { ...ignored, [repo.repo_id]: on };
      ignoreFailed = false;
    } else {
      box.checked = ignored[repo.repo_id] ?? false;
      ignoreFailed = true;
    }
  }

  onMount(() => {
    load();
  });
</script>

<section class="workspace-mute" aria-labelledby="workspace-mute-title">
  <h3 id="workspace-mute-title">Repos and orgs</h3>

  <fieldset>
    <legend>Orgs</legend>
    {#each orgs as org (org)}
      <label>
        <input
          type="checkbox"
          checked={included.includes(org)}
          onchange={(e) => ontoggle(org, (e.currentTarget as HTMLInputElement).checked)}
        />
        {org}
      </label>
    {:else}
      <p class="none" data-testid="mute-no-orgs">No orgs are known yet. Use Choose orgs in the sidebar to fetch yours from GitHub.</p>
    {/each}
  </fieldset>

  <fieldset>
    <legend>Repos</legend>
    {#each repos as repo (repo.repo_id)}
      <label>
        <input
          type="checkbox"
          checked={repo.muted}
          onchange={(e) => setMuted(repo, e.currentTarget as HTMLInputElement)}
        />
        Mute {repo.full_name}
      </label>
      <label>
        <input
          type="checkbox"
          checked={ignored[repo.repo_id] ?? false}
          onchange={(e) => setIgnored(repo, e.currentTarget as HTMLInputElement)}
        />
        Ignore {repo.full_name}
      </label>
    {:else}
      {#if !failed}<p class="none" data-testid="mute-no-repos">No repos yet. They appear after the first sync of an org you turn on; then you can mute one (its PRs stay out of the inbox) or ignore it (it is not synced at all).</p>{/if}
    {/each}
  </fieldset>

  {#if ignoreFailed}
    <p role="alert">Couldn't save the repo ignore. Try again.</p>
  {/if}
  {#if failed}
    <p role="alert">Couldn't save the repo mute. Try again.</p>
  {/if}
</section>

<style>
  .workspace-mute { padding: 0 var(--s-7) var(--s-6); font: var(--t-body); color: var(--text); max-width: 720px; }
  h3 { margin: var(--s-5) 0 var(--s-3); font: var(--t-label); text-transform: uppercase; letter-spacing: 0.06em; color: var(--muted); }
  fieldset { margin: 0 0 var(--s-4); padding: var(--s-2) var(--s-4); border: 1px solid var(--border); border-radius: var(--r-lg); background: var(--surface); }
  legend { padding: 0 var(--s-1); color: var(--text-2); font: var(--t-chip); font-weight: 500; }
  label { display: flex; align-items: center; gap: var(--s-2); padding: var(--s-1_5) 0; border-top: 1px solid var(--border); }
  legend + label { border-top: 0; }
  .none { margin: var(--s-2) 0; color: var(--muted); }
  [role="alert"] { color: var(--fail-fg); }
</style>
