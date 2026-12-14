<script lang="ts">
  // "Changed since you last looked" (U2, U11): a card naming the commits
  // pushed after the PR's last_viewed_sha. Commits come from the stored
  // COMMIT_PUSHED events (oldest first); with no new commit, or no earlier
  // view, nothing renders. "Mark seen" calls onseen and the card hides.
  import type { Event } from "../../bindings";
  import { newCommitsSince, normSha } from "../../stores/viewed";

  let {
    events,
    lastViewedSha,
    onseen = () => {},
  }: {
    events: Event[];
    lastViewedSha: string | null | undefined;
    onseen?: () => void;
  } = $props();

  let seen = $state(false);

  const commits = $derived(
    events
      .filter((e) => e.kind === "COMMIT_PUSHED" && normSha(e.head_sha) !== null)
      .sort((a, b) => Date.parse(a.occurred_at) - Date.parse(b.occurred_at)),
  );
  const count = $derived(
    newCommitsSince(
      commits.map((e) => e.head_sha),
      lastViewedSha,
    ),
  );
  const fresh = $derived(count === null || count <= 0 ? [] : commits.slice(commits.length - count));
</script>

{#if !seen && fresh.length > 0}
  <section class="changed" aria-label="Changed since you last looked" data-testid="changed-since">
    <h3>Changed since you last looked</h3>
    <p class="count" data-testid="changed-since-count">{fresh.length} new {fresh.length === 1 ? "commit" : "commits"}</p>
    <ul>
      {#each fresh as c (c.id)}
        <li data-testid="changed-since-commit"><code>{(c.head_sha ?? "").slice(0, 7)}</code>{c.actor_login ? ` by ${c.actor_login}` : ""}</li>
      {/each}
    </ul>
    <button
      type="button"
      data-testid="mark-seen"
      onclick={() => {
        seen = true;
        onseen();
      }}>Mark seen</button
    >
  </section>
{/if}

<style>
  .changed {
    margin: 0 0 var(--s-4);
    padding: var(--s-3) var(--s-4);
    border: 1px solid var(--needs);
    border-radius: var(--r-lg);
    background: var(--needs-bg);
    color: var(--needs-fg);
  }
  h3 {
    margin: 0 0 var(--s-2);
    font: var(--t-label);
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--needs-fg);
  }
  button {
    padding: var(--s-1) var(--s-3);
    border: 1px solid var(--needs);
    border-radius: var(--r-md);
    background: var(--surface);
    color: var(--needs-fg);
    font: var(--t-chip);
    cursor: pointer;
  }
  p,
  ul {
    margin: 0 0 var(--s-2);
    font: var(--t-body);
  }
  ul {
    padding-left: var(--s-5);
  }
</style>
