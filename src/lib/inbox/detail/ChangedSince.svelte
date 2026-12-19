<script lang="ts">
  // "Changed since you last looked" (U2, U11): a card naming the commits
  // pushed after the PR's last_viewed_sha. Commits come from the stored
  // COMMIT_PUSHED events (oldest first); with no new commit, or no earlier
  // view, nothing renders. "Mark seen" calls onseen and the card hides.
  import type { Event } from "../../bindings";
  import { newCommitsSince, normSha } from "../../stores/viewed";
  import { timelineEntries } from "./timeline";

  let {
    events,
    lastViewedSha,
    newEvents = null,
    onseen = () => {},
  }: {
    events: Event[];
    lastViewedSha: string | null | undefined;
    /** The row's count of events after last_viewed_at; the newest that many events are "new". */
    newEvents?: number | null;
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
  // The newest `newEvents` events that are not commits (those are listed above).
  const others = $derived.by(() => {
    const n = typeof newEvents === "number" && newEvents > 0 ? Math.floor(newEvents) : 0;
    if (n === 0) return [];
    const newest = timelineEntries(events, []).slice(-n);
    return newest.filter((e) => e.label !== "commit pushed");
  });
  const show = $derived(fresh.length > 0 || others.length > 0);
</script>

{#if !seen && show}
  <section class="changed" aria-label="Changed since you last looked" data-testid="changed-since">
    <h3>Changed since you last looked</h3>
    {#if fresh.length > 0}
      <p class="count" data-testid="changed-since-count">{fresh.length} new {fresh.length === 1 ? "commit" : "commits"}</p>
      <ul>
        {#each fresh as c (c.id)}
          <li data-testid="changed-since-commit"><code>{(c.head_sha ?? "").slice(0, 7)}</code>{c.actor_login ? ` by ${c.actor_login}` : ""}</li>
        {/each}
      </ul>
    {/if}
    {#if others.length > 0}
      <p class="count" data-testid="changed-since-other-count">{others.length} other {others.length === 1 ? "update" : "updates"}</p>
      <ul>
        {#each others as o (o.key)}
          <li data-testid="changed-since-other">{o.actor ?? "someone"}: {o.label}</li>
        {/each}
      </ul>
    {/if}
    <button
      type="button"
      class="btn sm"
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
    border: 1px solid var(--border);
    border-left: 3px solid var(--needs);
    border-radius: var(--r-lg);
    background: var(--needs-bg);
    color: var(--needs-fg);
  }
  h3 { margin: 0 0 var(--s-1); font: var(--t-heading); color: var(--needs-fg); }
  p, ul { margin: 0 0 var(--s-2); font: var(--t-body); }
  ul { padding-left: var(--s-5); }
</style>
