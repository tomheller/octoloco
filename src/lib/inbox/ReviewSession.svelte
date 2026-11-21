<script lang="ts">
  // Focused review session (U21). Ephemeral and local: the user selects
  // Needs-me PRs, the selection becomes the session queue, they step through
  // it marking each done or skipped, and ending shows a local summary. No
  // history is kept and nothing is written to GitHub.
  //
  // Interaction (captured here for Claude Design to refine):
  //   select  -> checklist of Needs-me PRs + "Start session" (disabled empty)
  //   active  -> one PR at a time, Previous / Next move only within the queue,
  //              Done / Skip mark the current PR, "End session" finishes
  //   summary -> completed and skipped counts, "New session" returns to select
  import type { InboxRow } from "../bindings";

  let {
    rows,
    onselect = () => {},
  }: {
    /** Candidate PRs; only Needs-me rows are offered. */
    rows: InboxRow[];
    /** Called with the PR id each time navigation lands on a PR. */
    onselect?: (id: string) => void;
  } = $props();

  type Phase = "select" | "active" | "summary";
  type Mark = "done" | "skipped";

  const candidates = $derived(rows.filter((r) => r.bucket === "NEEDS_ME"));

  let phase = $state<Phase>("select");
  let picked = $state<string[]>([]);
  let queue = $state<string[]>([]);
  let index = $state(0);
  let marks = $state<Record<string, Mark>>({});

  const current = $derived(queue[index] ?? null);
  const currentRow = $derived(candidates.find((r) => r.node_id === current) ?? null);
  const completed = $derived(Object.values(marks).filter((m) => m === "done").length);
  const skipped = $derived(Object.values(marks).filter((m) => m === "skipped").length);

  function toggle(id: string) {
    picked = picked.includes(id) ? picked.filter((p) => p !== id) : [...picked, id];
  }

  function land(i: number) {
    if (i < 0 || i >= queue.length) return;
    index = i;
    onselect(queue[i]);
  }

  function start() {
    // Keep candidate order, drop ids no longer offered; empty cannot start.
    const ids = candidates.map((r) => r.node_id).filter((id) => picked.includes(id));
    if (ids.length === 0) return;
    queue = ids;
    marks = {};
    phase = "active";
    land(0);
  }

  function mark(m: Mark) {
    if (current === null) return;
    marks = { ...marks, [current]: m };
    if (index < queue.length - 1) land(index + 1);
  }

  function end() {
    phase = "summary";
  }

  function reset() {
    picked = [];
    queue = [];
    marks = {};
    index = 0;
    phase = "select";
  }
</script>

<section class="review-session" aria-label="Review session">
  {#if phase === "select"}
    <h2>Start a review session</h2>
    {#if candidates.length === 0}
      <p data-testid="session-empty">No Needs-me PRs to review.</p>
    {:else}
      <ul class="pick-list">
        {#each candidates as r (r.node_id)}
          <li>
            <label>
              <input
                type="checkbox"
                checked={picked.includes(r.node_id)}
                onchange={() => toggle(r.node_id)}
              />
              <span>#{r.number} {r.title}</span>
            </label>
          </li>
        {/each}
      </ul>
    {/if}
    <button type="button" disabled={picked.length === 0} onclick={start}>Start session</button>
  {:else if phase === "active"}
    <h2>Review session</h2>
    <p data-testid="session-position">{index + 1} of {queue.length}</p>
    {#if currentRow}
      <p data-testid="session-current">#{currentRow.number} {currentRow.title}</p>
    {/if}
    <div class="session-actions">
      <button type="button" disabled={index === 0} onclick={() => land(index - 1)}>Previous</button>
      <button type="button" disabled={index >= queue.length - 1} onclick={() => land(index + 1)}>Next</button>
      <button type="button" onclick={() => mark("done")}>Done</button>
      <button type="button" onclick={() => mark("skipped")}>Skip</button>
      <button type="button" onclick={end}>End session</button>
    </div>
  {:else}
    <h2>Session summary</h2>
    <p data-testid="session-completed">Completed: {completed}</p>
    <p data-testid="session-skipped">Skipped: {skipped}</p>
    <button type="button" onclick={reset}>New session</button>
  {/if}
</section>
