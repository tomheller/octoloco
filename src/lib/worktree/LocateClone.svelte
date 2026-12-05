<script lang="ts">
  // W10: the worktree action for a PR's repo. A repo with no local_path gets
  // the action disabled with a stated reason, a "Locate clone" picker that
  // stores the chosen directory through set_repo_local_path, and a banner
  // with the `gh repo clone` command for that repo.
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
  const cloneCommand = $derived(`gh repo clone ${repoFullName}`);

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
