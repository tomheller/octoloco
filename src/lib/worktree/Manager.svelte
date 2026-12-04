<script lang="ts">
  // U28: lists every recorded worktree. Removing one takes two steps: the
  // Remove button asks for confirmation, then the clean-status check runs and
  // the removal is refused when the worktree has uncommitted changes (W2).
  type Recorded = { id: number; path: string; branch: string; head_sha: string };

  let {
    worktrees = [],
    isClean,
    onremove,
  }: {
    worktrees?: Recorded[];
    isClean: (path: string) => Promise<boolean>;
    onremove: (path: string) => Promise<void>;
  } = $props();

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
  <h2 id="worktree-manager-title">Worktrees</h2>

  {#if worktrees.length === 0}
    <p>No worktrees recorded.</p>
  {:else}
    <ul data-testid="worktree-list">
      {#each worktrees as wt (wt.id)}
        <li data-testid="worktree-row">
          <code>{wt.path}</code>
          <span>{wt.branch}</span>
          {#if pending === wt.path}
            <span role="alert">Remove {wt.path}?</span>
            <button type="button" disabled={busy} onclick={() => confirmRemove(wt.path)}>Confirm remove</button>
            <button type="button" onclick={() => (pending = null)}>Keep</button>
          {:else}
            <button type="button" onclick={() => (pending = wt.path)}>Remove</button>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}

  {#if message}
    <p role="status">{message}</p>
  {/if}
</section>
