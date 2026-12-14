<script lang="ts">
  // U28: lists every recorded worktree. Removing one takes two steps: the
  // Remove button asks for confirmation, then the clean-status check runs and
  // the removal is refused when the worktree has uncommitted changes (W2).
  import Icon from "../shell/Icon.svelte";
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
  <header class="head">
    <h2 id="worktree-manager-title">Worktrees</h2>
    <span class="sub">{worktrees.length} {worktrees.length === 1 ? "worktree" : "worktrees"}</span>
  </header>

  {#if worktrees.length === 0}
    <p class="empty">No worktrees recorded.</p>
  {:else}
    <ul data-testid="worktree-list">
      {#each worktrees as wt (wt.id)}
        <li data-testid="worktree-row">
          <span class="ic"><Icon name="worktree" size={15} /></span>
          <span class="what">
            <code>{wt.path}</code>
            <span class="branch">{wt.branch}</span>
          </span>
          <span class="acts">
            {#if pending === wt.path}
              <span role="alert" class="ask">Remove {wt.path}?</span>
              <button type="button" class="danger" disabled={busy} onclick={() => confirmRemove(wt.path)}>Confirm remove</button>
              <button type="button" onclick={() => (pending = null)}>Keep</button>
            {:else}
              <button type="button" onclick={() => (pending = wt.path)}>Remove</button>
            {/if}
          </span>
        </li>
      {/each}
    </ul>
  {/if}

  {#if message}
    <p role="status">{message}</p>
  {/if}
</section>

<style>
  .worktree-manager { padding: var(--s-5) var(--s-7); font: var(--t-body); color: var(--text); max-width: 960px; }
  .head { display: flex; align-items: baseline; gap: var(--s-3); margin-bottom: var(--s-4); }
  h2 { margin: 0; font: var(--t-title); }
  .sub { color: var(--muted); }
  .empty { color: var(--muted); }
  ul { margin: 0; padding: 0; list-style: none; border: 1px solid var(--border); border-radius: var(--r-lg); background: var(--surface); overflow: hidden; }
  li { display: grid; grid-template-columns: 28px minmax(0, 1fr) auto; align-items: center; gap: var(--s-3); padding: var(--s-3) var(--s-4); border-top: 1px solid var(--border); }
  li:first-child { border-top: 0; }
  .ic { color: var(--muted); display: inline-flex; }
  .what { display: flex; flex-direction: column; gap: var(--s-0_5); min-width: 0; }
  code { font: var(--t-mono); color: var(--text); overflow-wrap: anywhere; }
  .branch { font: var(--t-mono); color: var(--muted); }
  .acts { display: inline-flex; align-items: center; gap: var(--s-2); }
  .ask { color: var(--attn-fg); font-weight: 500; }
  button { height: 30px; padding: 0 var(--s-3); border: 1px solid var(--border-2); border-radius: var(--r-md); background: var(--surface); color: var(--text); font: var(--t-body); cursor: pointer; }
  button.danger { border-color: var(--danger); background: var(--fail-bg); color: var(--fail-fg); }
  button:disabled { opacity: 0.6; cursor: default; }
  [role="status"] { margin-top: var(--s-3); color: var(--text-2); }
</style>
