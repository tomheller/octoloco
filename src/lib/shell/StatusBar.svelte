<script lang="ts">
  import type { StatusBarFacts } from "../status/bar";

  let { facts }: { facts: StatusBarFacts } = $props();
  const fmt = (n: number) => n.toLocaleString("en-US");
</script>

<footer class="statusbar" data-testid="status-bar">
  <span data-testid="last-synced">
    Last synced {facts.lastSynced ?? "never"}
  </span>
  <span data-testid="rate">
    API {facts.rate ? `${fmt(facts.rate.remaining)} / ${fmt(facts.rate.limit)}` : "—"}
  </span>
  <span data-testid="errors" class:has-errors={facts.errors.length > 0}>
    {#if facts.errors.length === 0}
      No errors
    {:else}
      {facts.errors.length} {facts.errors.length === 1 ? "error" : "errors"}: {facts.errors.join(", ")}
    {/if}
  </span>
</footer>

<style>
  .statusbar {
    flex: 0 0 auto;
    display: flex;
    align-items: center;
    gap: var(--s-5);
    height: 26px;
    padding: 0 var(--s-4);
    background: var(--rail);
    border-top: 1px solid var(--border);
    font: var(--t-mono);
    color: var(--muted);
  }
  .has-errors {
    color: var(--fail-fg);
  }
</style>
