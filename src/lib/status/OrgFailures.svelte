<script lang="ts">
  // DESIGN.md "Partial sync failure": scoped to what failed. Each org whose
  // last run failed gets a card with a fixed-text reason (never backend text),
  // a note that cached data is shown, and Retry. Everything else keeps working.
  import Icon from "../shell/Icon.svelte";
  import type { OrgResult } from "./syncRun";

  let {
    orgs = [],
    lastGood = null,
    onretry = () => {},
  }: {
    /** The last finished run's per-org results. */
    orgs?: OrgResult[];
    /** Time of the last good sync, already formatted, or null. */
    lastGood?: string | null;
    onretry?: () => void;
  } = $props();

  const REASON: Record<string, string> = {
    Forbidden: "GitHub refused access. This org may require SAML single sign-on for your token.",
    NotAuthenticated: "GitHub did not accept your sign-in. Run gh auth login in a terminal.",
    RateLimited: "GitHub's rate limit was reached. It resets within the hour.",
    Network: "GitHub could not be reached.",
    GhMissing: "The GitHub CLI was not found.",
  };
  const reason = (code: string | null) => (code && REASON[code]) || "GitHub returned an error for this org.";

  const failed = $derived(orgs.filter((o) => !o.ok));
</script>

{#each failed as o (o.org)}
  <section class="card" role="status" data-testid="org-failure" data-org={o.org}>
    <header>
      <span class="ic"><Icon name="warn" size={16} /></span>
      <strong>{o.org} didn't sync</strong>
      {#if lastGood}<span class="good">last good: {lastGood}</span>{/if}
    </header>
    <p>{reason(o.error)} Showing cached data for its repos.</p>
    <div class="acts"><button type="button" onclick={onretry}>Retry</button></div>
  </section>
{/each}

<style>
  .card { margin: 0 0 var(--s-3); padding: var(--s-3) var(--s-4); border-radius: var(--r-lg); background: var(--attn-bg); color: var(--attn-fg); display: flex; flex-direction: column; gap: var(--s-2); font: var(--t-body); }
  header { display: flex; align-items: center; gap: var(--s-2); }
  .ic { display: inline-flex; }
  strong { font-weight: 600; }
  .good { margin-left: auto; font: var(--t-label); }
  p { margin: 0; }
  .acts { display: flex; gap: var(--s-2); }
  button { height: 28px; padding: 0 12px; border: 1px solid currentColor; border-radius: var(--r-md); background: var(--surface); color: var(--attn-fg); font: var(--t-chip); font-weight: 600; cursor: pointer; }
</style>
