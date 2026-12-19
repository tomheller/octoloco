<script lang="ts">
  // Focused review session (U21). Ephemeral and local: the user selects
  // Needs-me PRs, the selection becomes the session queue, they step through
  // it marking each done or skipped, and ending shows a local summary. No
  // history is kept and nothing is written to GitHub.
  //
  // Interaction (captured here for Claude Design to refine):
  //   select  -> checklist of Needs-me PRs + "Start session" (disabled empty);
  //              with an api, a "Fit to time" door to the plan screen
  //   plan    -> (U46, U49) pick 15/30/60/90 or custom minutes; the app plans
  //              which Needs-me PRs fit, with each estimate and why; remove a
  //              PR, add one left out, change the budget or order to re-plan,
  //              then "Start session" runs the plan as the queue
  //   active  -> one PR at a time, Previous / Next move only within the queue,
  //              Done / Skip mark the current PR, "End session" finishes
  //   summary -> completed and skipped counts, "New session" returns to select
  import type { InboxRow, LeftOut, PlannedPr, SessionOrder, SessionPlan } from "../bindings";
  import type { Api } from "../api";
  import { estLabel } from "./rowMeta";

  let {
    rows,
    onselect = () => {},
    api = null,
  }: {
    /** Plans the session (U46); without it the session is pick-yourself only. */
    api?: Partial<Pick<Api, "planReviewSession">> | null;
    /** Candidate PRs; only Needs-me rows are offered. */
    rows: InboxRow[];
    /** Called with the PR id each time navigation lands on a PR. */
    onselect?: (id: string) => void;
  } = $props();

  type Phase = "select" | "plan" | "active" | "summary";
  type Mark = "done" | "skipped";

  const candidates = $derived(rows.filter((r) => r.bucket === "NEEDS_ME"));

  let phase = $state<Phase>("select");
  let picked = $state<string[]>([]);
  let queue = $state<string[]>([]);
  let index = $state(0);
  let marks = $state<Record<string, Mark>>({});

  // Plan screen (U49). The budget and order drive a fresh plan; remove and
  // add edit the shown plan only, and changing the budget re-plans from scratch.
  const BUDGETS = [15, 30, 60, 90];
  /** Minutes the planner adds to each PR for switching; mirrors OVERHEAD_MIN in the Rust planner. */
  const OVERHEAD_MIN = 1;
  let budget = $state(30);
  let custom = $state("");
  let order = $state<SessionOrder>("Value");
  let planning = $state(false);
  let planError = $state(false);
  let speed = $state(1);
  let planItems = $state<PlannedPr[]>([]);
  let leftOut = $state<LeftOut[]>([]);
  let token = 0;
  /** The plan's per-PR estimates once a planned session has started. */
  let estimates = $state<Record<string, number | null>>({});

  const planned = $derived(planItems.reduce((n, p) => n + (p.est_min ?? 0) + OVERHEAD_MIN, 0));
  const overBy = $derived(Math.max(0, Math.round((planned - budget) * 2) / 2));

  async function runPlan() {
    if (!api?.planReviewSession) return;
    const mine = ++token;
    planning = true;
    planError = false;
    const r = await api.planReviewSession(budget, order);
    if (mine !== token) return;
    planning = false;
    if ("error" in r) {
      planError = true;
      return;
    }
    const p: SessionPlan = r.ok;
    planItems = p.items;
    leftOut = p.left_out;
    speed = p.speed ?? 1;
  }

  function openPlan() {
    phase = "plan";
    void runPlan();
  }

  function setBudget(n: number) {
    if (!Number.isFinite(n) || n < 5) return;
    budget = Math.min(480, Math.round(n));
    void runPlan();
  }

  function applyCustom() {
    const n = Number(custom);
    if (custom.trim() !== "" && Number.isFinite(n)) setBudget(n);
  }

  function setOrder(o: SessionOrder) {
    if (o === order) return;
    order = o;
    void runPlan();
  }

  function removePlanned(id: string) {
    const gone = planItems.find((p) => p.pr_id === id);
    if (!gone) return;
    planItems = planItems.filter((p) => p.pr_id !== id);
    leftOut = [...leftOut, { pr_id: gone.pr_id, repo_full_name: gone.repo_full_name, number: gone.number, title: gone.title, reason: gone.reason, est_min: gone.est_min, base_min: gone.base_min, value: gone.value, cause: "NoRoom" }];
  }

  function addLeftOut(id: string) {
    const l = leftOut.find((x) => x.pr_id === id);
    if (!l) return;
    leftOut = leftOut.filter((x) => x.pr_id !== id);
    planItems = [...planItems, { pr_id: l.pr_id, repo_full_name: l.repo_full_name, number: l.number, title: l.title, reason: l.reason, est_min: l.est_min, base_min: l.base_min, value: l.value, why: ["added by you"] }];
  }

  function startPlan() {
    const ids = planItems.map((p) => p.pr_id).filter((id) => candidates.some((r) => r.node_id === id));
    if (ids.length === 0) return;
    estimates = Object.fromEntries(planItems.map((p) => [p.pr_id, p.est_min]));
    queue = ids;
    marks = {};
    phase = "active";
    land(0);
  }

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
    estimates = {};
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
    estimates = {};
    index = 0;
    phase = "select";
  }
</script>

<section class="review-session" aria-label="Review session">
  {#if phase === "select"}
    <header class="bar">
      <h2>Start a review session</h2>
      {#if api?.planReviewSession && candidates.length > 0}
        <button type="button" class="link fit" data-testid="session-fit" onclick={openPlan}>Fit to time…</button>
      {/if}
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
  {:else if phase === "plan"}
    <header class="bar">
      <h2>Plan a session</h2>
      <button type="button" class="link" onclick={() => (phase = "select")}>Pick myself</button>
    </header>
    <div class="budget" role="group" aria-label="Time budget">
      {#each BUDGETS as m (m)}
        <button type="button" class="chip" aria-pressed={budget === m} onclick={() => { custom = ""; setBudget(m); }}>{m} min</button>
      {/each}
      <label class="custom">
        <span class="sr">Custom minutes</span>
        <input
          type="number"
          min="5"
          max="480"
          placeholder="Custom"
          value={custom}
          oninput={(e) => (custom = (e.currentTarget as HTMLInputElement).value)}
          onchange={applyCustom}
          onkeydown={(e) => e.key === "Enter" && applyCustom()}
          data-testid="session-custom"
        />
      </label>
      <select class="order" aria-label="Order" value={order} onchange={(e) => setOrder((e.currentTarget as HTMLSelectElement).value as SessionOrder)}>
        <option value="Value">Most important first</option>
        <option value="QuickWins">Quick wins first</option>
      </select>
    </div>
    {#if planError}
      <p class="err" role="alert" data-testid="plan-error">Couldn't plan a session. <button type="button" class="link" onclick={() => void runPlan()}>Try again</button></p>
    {:else if planning && planItems.length === 0 && leftOut.length === 0}
      <p class="muted" role="status">Planning…</p>
    {:else}
      <p class="total" class:over={overBy > 0} data-testid="plan-total">
        {planItems.length} {planItems.length === 1 ? "PR" : "PRs"} · about {Math.round(planned)} of {budget} min{#if overBy > 0}, {overBy} over{/if}
        {#if Math.abs(speed - 1) >= 0.05}<span class="pace" data-testid="plan-pace">at your pace ({speed.toFixed(1)}× the average)</span>{/if}
      </p>
      {#if planItems.length === 0}
        <p class="muted" data-testid="plan-empty">{leftOut.length === 0 ? "Nothing to review right now." : "Nothing fits in this time. Try a longer one."}</p>
      {:else}
        <ol class="plan" data-testid="plan-list">
          {#each planItems as p (p.pr_id)}
            <li data-testid="plan-item" data-id={p.pr_id}>
              <span class="est">{estLabel(p.est_min) ?? "?"}</span>
              <span class="what">
                <span class="t" title={p.title}>#{p.number} {p.title}</span>
                <span class="repo">{p.repo_full_name}</span>
                <span class="why">{p.why.join(" · ")}</span>
              </span>
              <button type="button" class="link" aria-label="Remove #{p.number} {p.title}" onclick={() => removePlanned(p.pr_id)}>Remove</button>
            </li>
          {/each}
        </ol>
      {/if}
      {#if leftOut.length > 0}
        <h3 class="sub">Not in this plan</h3>
        <ul class="plan left" data-testid="plan-left-out">
          {#each leftOut as l (l.pr_id)}
            <li data-testid="plan-left-item" data-id={l.pr_id} data-cause={l.cause}>
              <span class="est">{estLabel(l.est_min) ?? "?"}</span>
              <span class="what">
                <span class="t" title={l.title}>#{l.number} {l.title}</span>
                <span class="why">{l.cause === "TooBig" ? "Longer than your whole budget" : "Doesn't fit beside the others"}</span>
              </span>
              <button type="button" class="link" aria-label="Add #{l.number} {l.title}" onclick={() => addLeftOut(l.pr_id)}>Add</button>
            </li>
          {/each}
        </ul>
      {/if}
    {/if}
    <footer class="foot">
      <button type="button" class="go" disabled={planItems.length === 0 || planning} onclick={startPlan}>Start session</button>
    </footer>
  {:else if phase === "active"}
    <h2>Review session</h2>
    <p class="pos" data-testid="session-position">{index + 1} of {queue.length}</p>
    <div class="meter" aria-hidden="true"><span style:width="{((index + 1) / queue.length) * 100}%"></span></div>
    {#if currentRow}
      <p class="cur" data-testid="session-current" title={currentRow.title}>#{currentRow.number} {currentRow.title}</p>
      <p class="repo">{currentRow.repo_full_name}{#if estLabel(estimates[currentRow.node_id])} · <span data-testid="session-est">{estLabel(estimates[currentRow.node_id])}</span>{/if}</p>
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
  .fit { margin-right: var(--s-2); }
  .budget { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s-2); }
  .chip { padding: var(--s-1) var(--s-3); border: 1px solid var(--border-2); border-radius: var(--r-pill); background: var(--surface); color: var(--text); font: var(--t-chip); cursor: pointer; }
  .chip[aria-pressed="true"] { background: var(--primary); border-color: var(--primary); color: var(--on-primary); }
  .custom input { width: 10ch; padding: var(--s-1) var(--s-2); border: 1px solid var(--border-2); border-radius: var(--r-md); background: var(--surface); color: var(--text); font: var(--t-chip); }
  .order { margin-left: auto; padding: var(--s-1) var(--s-2); border: 1px solid var(--border-2); border-radius: var(--r-md); background: var(--surface); color: var(--text); font: var(--t-chip); }
  .total { font: var(--t-row); }
  .total.over { color: var(--fail-fg); }
  .pace, .muted { color: var(--muted); font: var(--t-chip); }
  .pace { margin-left: var(--s-2); }
  .err { color: var(--fail-fg); }
  .sub { margin: var(--s-2) 0 0; font: var(--t-chip); color: var(--muted); text-transform: none; }
  .plan { flex: 0 1 auto; min-height: 0; overflow-y: auto; margin: 0; padding: 0; list-style: none; border: 1px solid var(--border); border-radius: var(--r-lg); background: var(--surface); }
  .plan li { display: grid; grid-template-columns: 7ch minmax(0, 1fr) auto; align-items: start; gap: var(--s-3); padding: var(--s-2) var(--s-3); }
  .plan li + li { border-top: 1px solid var(--border); }
  .plan .est { color: var(--muted); font: var(--t-mono); font-variant-numeric: tabular-nums; white-space: nowrap; }
  .what { display: flex; flex-direction: column; min-width: 0; gap: 2px; }
  .why { color: var(--muted); font: var(--t-chip); font-weight: 400; }
  .left { opacity: 0.85; }
  .sr { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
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
