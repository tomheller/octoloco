<script lang="ts">
  // W10: the worktree action for a PR's repo. A repo with no local_path gets
  // the action disabled with a stated reason, a "Locate clone" picker that
  // stores the chosen directory through set_repo_local_path, and a banner
  // with the `git clone` command (over SSH) for that repo.
  let {
    repoId,
    repoFullName,
    localPath = null,
    setRepoLocalPath,
    pickDirectory,
    onopen = () => {},
    onlocated = () => {},
  }: {
    repoId: number;
    /** "org/name". */
    repoFullName: string;
    localPath?: string | null;
    setRepoLocalPath: (repoId: number, path: string) => Promise<unknown>;
    /** Asks the user for a directory; null when cancelled. Without it a text field is shown. */
    pickDirectory?: () => Promise<string | null>;
    onopen?: () => void;
    onlocated?: (path: string) => void;
  } = $props();

  let located = $state<string | null>(null);
  let typed = $state("");
  let error = $state<string | null>(null);
  let busy = $state(false);

  const path = $derived(localPath ?? located);
  const cloneCommand = $derived(`git clone git@github.com:${repoFullName}.git`);

  async function locate() {
    if (busy) return;
    busy = true;
    error = null;
    try {
      const chosen = pickDirectory ? await pickDirectory() : typed.trim();
      if (!chosen) return;
      await setRepoLocalPath(repoId, chosen);
      located = chosen;
      onlocated(chosen);
    } catch {
      error = `Could not save the clone location for ${repoFullName}.`;
    } finally {
      busy = false;
    }
  }
</script>

<div class="locate-clone" data-testid="locate-clone">
  <button
    type="button"
    data-testid="worktree-action"
    disabled={path === null}
    aria-describedby={path === null ? "worktree-reason" : undefined}
    onclick={onopen}>Open worktree</button>

  {#if path === null}
    <p id="worktree-reason" data-testid="worktree-reason">
      {repoFullName} has no local clone, so a worktree cannot be opened.
    </p>
    <div class="banner" data-testid="clone-banner" role="note">
      <p>Clone it with <code data-testid="clone-command">{cloneCommand}</code>, or point to an existing clone.</p>
      {#if !pickDirectory}
        <input type="text" aria-label="Clone directory" bind:value={typed} />
      {/if}
      <button type="button" disabled={busy} onclick={locate}>Locate clone</button>
    </div>
    {#if error}
      <p role="alert">{error}</p>
    {/if}
  {/if}
</div>

<style>
  .locate-clone { display: flex; flex-direction: column; gap: var(--s-2); font: var(--t-body); color: var(--text); }
  button { height: 30px; padding: 0 var(--s-3); border: 1px solid var(--border-2); border-radius: var(--r-md); background: var(--surface); color: var(--text-2); font: var(--t-chip); font-weight: 500; cursor: pointer; align-self: flex-start; }
  button:disabled { opacity: 0.55; cursor: not-allowed; }
  #worktree-reason { margin: 0; color: var(--text-2); font-size: 12px; }
  .banner { display: flex; flex-direction: column; gap: var(--s-2); padding: var(--s-3); border: 1px solid var(--border); border-radius: var(--r-lg); background: var(--surface); box-shadow: var(--shadow-pop, none); }
  .banner p { margin: 0; color: var(--text-2); }
  code { display: block; margin-top: var(--s-1); padding: 6px 8px; border-radius: var(--r-sm); background: var(--bg); font: var(--t-mono); color: var(--text); }
  input { height: 32px; padding: 0 10px; border: 1px solid var(--border-2); border-radius: var(--r-md); background: var(--surface); color: var(--text); font: var(--t-mono); }
  .banner button { background: var(--primary); color: var(--on-primary); border: 0; font-weight: 600; }
  [role="alert"] { margin: 0; color: var(--fail-fg); }
</style>
