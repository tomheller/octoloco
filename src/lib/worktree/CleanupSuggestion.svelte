<script lang="ts">
  // U29: a "clean up?" suggestion for a merged or closed PR that still has a
  // live worktree. Nothing is removed until the user confirms.
  type PrState = "OPEN" | "MERGED" | "CLOSED";

  let {
    prState,
    hasWorktree,
    onconfirm,
  }: {
    prState: PrState;
    hasWorktree: boolean;
    onconfirm: () => void;
  } = $props();

  const suggest = $derived(hasWorktree && (prState === "MERGED" || prState === "CLOSED"));
  let asked = $state(false);
</script>

{#if suggest}
  <div class="cleanup-suggestion" data-testid="cleanup-suggestion">
    {#if asked}
      <p role="alert">Remove this PR's worktree? Nothing is removed until you confirm.</p>
      <button type="button" onclick={() => { asked = false; onconfirm(); }}>Remove worktree</button>
      <button type="button" onclick={() => (asked = false)}>Keep</button>
    {:else}
      <p>This PR is {prState.toLowerCase()}. Clean up its worktree?</p>
      <button type="button" onclick={() => (asked = true)}>Clean up?</button>
    {/if}
  </div>
{/if}
