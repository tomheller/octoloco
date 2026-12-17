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
    <header class="bar">
      <h2>Start a review session</h2>
      {#if candidates.length > 0}
        <span class="count" data-testid="session-picked">{picked.length} of {candidates.length} selected</span>
        <button type="button" class="link" onclick={() => (picked = candidates.map((r) => r.node_id))}>Select all</button>
        <button type="button" class="link" disabled={picked.length === 0} onclick={() => (picked = [])}>Clear</button>
      {/if}
    </header>
    {#if candidates.length === 0}
      <p data-testid="session-empty">No Needs-me PRs to review.</p>
    {:else}
      <ul class="pick-list">
        {#each candidates as r (r.node_id)}
          <li>
            <label title={r.title}>
              <input
                type="checkbox"
                checked={picked.includes(r.node_id)}
                onchange={() => toggle(r.node_id)}
              />
              <span class="t">#{r.number} {r.title}</span>
              <span class="repo">{r.repo_full_name}</span>
            </label>
          </li>
        {/each}
      </ul>
    {/if}
    <footer class="foot">
      <button type="button" class="go" disabled={picked.length === 0} onclick={start}>Start session</button>
    </footer>
  {:else if phase === "active"}
    <h2>Review session</h2>
    <p class="pos" data-testid="session-position">{index + 1} of {queue.length}</p>
    <div class="meter" aria-hidden="true"><span style:width="{((index + 1) / queue.length) * 100}%"></span></div>
    {#if currentRow}
      <p class="cur" data-testid="session-current" title={currentRow.title}>#{currentRow.number} {currentRow.title}</p>
      <p class="repo">{currentRow.repo_full_name}</p>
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

<style>
  .review-session { display: flex; flex-direction: column; min-height: 0; height: 100%; gap: var(--s-3); font: var(--t-body); color: var(--text); }
  h2 { margin: 0; font: var(--t-heading); }
  p { margin: 0; }
  .bar { display: flex; align-items: center; flex-wrap: wrap; gap: var(--s-3); }
  .bar h2 { margin-right: auto; }
  .count { color: var(--muted); font: var(--t-mono); }
  .link { border: 0; background: none; padding: 0; color: var(--needs-fg); font: var(--t-chip); cursor: pointer; }
  .link:disabled { color: var(--muted); cursor: default; }
  /* The list scrolls on its own; the Start button stays in reach under it. */
  .pick-list { flex: 1 1 auto; min-height: 0; overflow-y: auto; margin: 0; padding: 0; list-style: none; border: 1px solid var(--border); border-radius: var(--r-lg); background: var(--surface); }
  .pick-list li + li { border-top: 1px solid var(--border); }
  .pick-list label { display: grid; grid-template-columns: auto minmax(0, 1fr) auto; align-items: center; gap: var(--s-3); padding: var(--s-2) var(--s-3); cursor: pointer; }
  .pick-list label:hover { background: var(--hover); }
  .t { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font: var(--t-row); }
  .repo { min-width: 0; max-width: 40ch; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--muted); font: var(--t-mono); }
  .foot { flex: none; padding-bottom: var(--s-1); }
  .go { padding: var(--s-1) var(--s-4); border: 1px solid var(--primary); border-radius: var(--r-md); background: var(--primary); color: var(--on-primary); font: var(--t-row); cursor: pointer; }
  .go:disabled { opacity: 0.5; cursor: default; }
  .pos { color: var(--muted); font: var(--t-mono); }
  .meter { height: 4px; border-radius: var(--r-pill); background: var(--neutral-bg); overflow: hidden; }
  .meter span { display: block; height: 100%; background: var(--needs); }
  .cur { font: var(--t-row); font-weight: 600; overflow-wrap: anywhere; display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 3; line-clamp: 3; overflow: hidden; }
  .session-actions { display: flex; flex-wrap: wrap; gap: var(--s-2); }
  .session-actions button, .review-session > button { padding: var(--s-1) var(--s-3); border: 1px solid var(--border-2); border-radius: var(--r-md); background: var(--surface); color: var(--text); font: var(--t-chip); cursor: pointer; }
  .session-actions button:disabled { opacity: 0.5; cursor: default; }
  .session-actions button:hover:not(:disabled), .review-session > button:hover { background: var(--hover); }
</style>
