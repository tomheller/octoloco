<script lang="ts">
  // Focused review session (U21). Ephemeral and local: the user selects
  // Needs-me PRs, the selection becomes the session queue, they step through
  // it marking each done or skipped, and ending shows a local summary. No
  // history is kept and nothing is written to GitHub.
  //
  // Interaction (captured here for Claude Design to refine):
  //   select  -> checklist of Needs-me PRs + "Start session" (disabled empty);
  //              with an api, a "Plan by time" way back to the plan screen
  //   plan    -> (U46, U49) pick 15/30/60/90 or custom minutes; the app plans
  //              which Needs-me PRs fit, with each estimate and why; remove a
  //              PR, add one left out, change the budget or order to re-plan,
  //              then "Start session" runs the plan as the queue
  //   active  -> one PR at a time, Previous / Next move only within the queue,
  //              Done / Skip mark the current PR, "End session" finishes.
  //              A clock runs on the current PR (U50): elapsed against the
  //              budget for a planned session, a soft "time's up" nudge that
  //              never ends the session, and Pause / Resume.
  //   summary -> completed and skipped counts, minutes spent per PR against
  //              its estimate; a planned session is saved to the local history
  //              (D10) as it ends; "New session" returns to select
  import { onDestroy, onMount } from "svelte";
  import type { InboxRow, LeftOut, PlannedPr, SessionOrder, SessionPlan } from "../bindings";
  import type { Api } from "../api";
  import { estLabel } from "./rowMeta";
  import { budgetShare, fmtClock, fmtSpent } from "./sessionTime";
  import { loadRead, saveRead, type SessionState } from "./sessionState";

  let {
    rows,
    onselect = () => {},
    onread,
    onstate,
    ondone,
    api = null,
    clock = () => Date.now(),
  }: {
    /** Plans the session (U46) and saves it to history (D10); without it the session is pick-yourself only. */
    api?: Partial<Pick<Api, "planReviewSession" | "recordReviewSession">> | null;
    /** Milliseconds now; tests pass their own. */
    clock?: () => number;
    /** Candidate PRs; only Needs-me rows are offered. */
    rows: InboxRow[];
    /** Called each time navigation lands on a PR; the row is as last known, also when the PR left Needs me. */
    onselect?: (id: string, row: InboxRow | null) => void;
    /** Opens the PR's changes (U67); without it the session does not offer to. */
    onread?: (id: string, row: InboxRow | null) => void;
    /** Told what the running session is on, and null when none runs. */
    onstate?: (s: SessionState | null) => void;
    /**
     * Marks the PR done in the inbox, as the Done key does anywhere; resolves
     * true once it is. Without it the session's Done only records the result.
     */
    ondone?: (id: string) => Promise<boolean>;
  } = $props();

  type Phase = "select" | "plan" | "active" | "summary";
  type Mark = "done" | "skipped";

  const candidates = $derived(rows.filter((r) => r.bucket === "NEEDS_ME"));

  let phase = $state<Phase>("select");
  let picked = $state<string[]>([]);
  /** Each queued PR as it was when the session started: a PR marked done leaves the Needs-me list, and the summary still names it. */
  let snap = $state<Record<string, InboxRow>>({});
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
  /** The plan's unscaled estimate per PR, kept to record the session. */
  let bases = $state<Record<string, number | null>>({});
  let timed = $state(false);

  // The clock (U50). `spent` holds seconds per PR; the running PR's current
  // stretch is added on top, so nothing is lost when time is settled.
  let spent = $state<Record<string, number>>({});
  let paused = $state(false);
  let stamp = $state(0);
  let tickAt = $state(0);
  let nudged = $state(false);
  let sessionId = "";
  let recorded = $state<"idle" | "saved" | "failed">("idle");

  const running = $derived(phase === "active" && !paused);
  const liveSpent = (id: string): number => (spent[id] ?? 0) + (running && id === current ? Math.max(0, (tickAt - stamp) / 1000) : 0);
  const elapsed = $derived(queue.reduce((n, id) => n + liveSpent(id), 0));
  const timeUp = $derived(timed && elapsed >= budget * 60);

  /** Adds the running PR's time up to now into `spent`. */
  function settle() {
    const t = clock();
    if (current !== null && phase === "active" && !paused) {
      spent = { ...spent, [current]: (spent[current] ?? 0) + Math.max(0, (t - stamp) / 1000) };
    }
    stamp = t;
    tickAt = t;
  }

  $effect(() => {
    if (!running) return;
    const h = setInterval(() => {
      tickAt = clock();
    }, 1000);
    return () => clearInterval(h);
  });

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

  // With a planner and something to review the session opens on the plan
  // screen (U46): the time-boxed plan is the default way in, and the
  // checklist stays one click away ("Pick myself").
  onMount(() => {
    if (api?.planReviewSession && candidates.length > 0) openPlan();
  });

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
    bases = Object.fromEntries(planItems.map((p) => [p.pr_id, p.base_min]));
    timed = true;
    begin(ids);
  }

  const current = $derived(queue[index] ?? null);
  const currentRow = $derived((current === null ? null : (candidates.find((r) => r.node_id === current) ?? snap[current])) ?? null);
  const completed = $derived(Object.values(marks).filter((m) => m === "done").length);
  const skipped = $derived(Object.values(marks).filter((m) => m === "skipped").length);

  function toggle(id: string) {
    picked = picked.includes(id) ? picked.filter((p) => p !== id) : [...picked, id];
  }

  function land(i: number) {
    if (i < 0 || i >= queue.length) return;
    if (phase === "active") {
      settle();
      paused = false;
      stamp = clock();
      tickAt = stamp;
    }
    index = i;
    onselect(queue[i], currentRow);
    if (read) onread?.(queue[i], currentRow);
  }

  function start() {
    // Keep candidate order, drop ids no longer offered; empty cannot start.
    const ids = candidates.map((r) => r.node_id).filter((id) => picked.includes(id));
    if (ids.length === 0) return;
    estimates = {};
    bases = {};
    timed = false;
    begin(ids);
  }

  function begin(ids: string[]) {
    queue = ids;
    snap = Object.fromEntries(rows.filter((r) => ids.includes(r.node_id)).map((r) => [r.node_id, r]));
    marks = {};
    spent = {};
    paused = false;
    nudged = false;
    recorded = "idle";
    sessionId = typeof crypto !== "undefined" && "randomUUID" in crypto ? crypto.randomUUID() : `s-${clock()}`;
    index = 0;
    stamp = clock();
    tickAt = stamp;
    phase = "active";
    land(0);
  }

  function mark(m: Mark) {
    if (current === null) return;
    settle();
    marks = { ...marks, [current]: m };
    if (index < queue.length - 1) land(index + 1);
  }

  /** The Done button: marks the PR done in the inbox when it can, which comes back through `handled`. */
  async function done() {
    const id = current;
    if (id === null) return;
    if (!ondone) return mark("done");
    if (await ondone(id)) handled(id, "done");
  }

  /**
   * A PR of the queue was dealt with outside the session (done or snoozed from
   * the detail pane or by key): count it, and move on if it was the current one.
   */
  export function handled(id: string, m: Mark) {
    if (phase !== "active" || !queue.includes(id) || marks[id] === m) return;
    if (id === current) return mark(m);
    marks = { ...marks, [id]: m };
  }

  function togglePause() {
    settle();
    paused = !paused;
    stamp = clock();
    tickAt = stamp;
  }

  async function end() {
    settle();
    phase = "summary";
    await save();
  }

  /** Saves a planned session's finished PRs to the local history; manual sessions have no estimate and are not kept. */
  async function save() {
    if (!timed || !api?.recordReviewSession) return;
    const results = queue
      .filter((id) => marks[id] !== undefined && (bases[id] ?? 0) > 0)
      .map((id) => {
        const row = candidates.find((r) => r.node_id === id) ?? snap[id];
        return { pr_id: id, reason: row?.reason ?? "REVIEW_REQUESTED", est_min: bases[id] as number, actual_min: (spent[id] ?? 0) / 60, done: marks[id] === "done" };
      });
    if (results.length === 0) return;
    const r = await api.recordReviewSession(sessionId, results);
    recorded = "error" in r ? "failed" : "saved";
  }

  /** Opens each PR in the review view as the session lands on it (U67). */
  let read = $state(loadRead());
  function setRead(on: boolean) {
    read = on;
    saveRead(on);
  }

  /** From the review view: the PR is dealt with there, and after the last one the session ends. */
  async function next(m: Mark): Promise<boolean> {
    const id = current;
    if (id === null || phase !== "active") return false;
    const last = index >= queue.length - 1;
    if (m === "skipped") mark("skipped");
    else {
      await done();
      if (marks[id] !== "done") return false;
    }
    if (last) await end();
    // Moving on from the review view stays in it.
    else if (!read && current !== null) onread?.(current, currentRow);
    return true;
  }
  $effect(() => {
    onstate?.(phase === "active" && current !== null ? { id: current, at: index + 1, total: queue.length, elapsed, budget: timed ? budget * 60 : null, paused, next } : null);
  });
  onDestroy(() => onstate?.(null));

  function reset() {
    picked = [];
    queue = [];
    marks = {};
    estimates = {};
    bases = {};
    timed = false;
    spent = {};
    paused = false;
    nudged = false;
    index = 0;
    phase = "select";
  }
</script>

{#snippet reading()}
  {#if onread}
    <label class="read"><input type="checkbox" checked={read} data-testid="session-read" onchange={(e) => setRead(e.currentTarget.checked)} />Open each PR's changes</label>
  {/if}
{/snippet}

<section class="review-session" aria-label="Review session">
  {#if phase === "select"}
    <header class="bar">
      <h2>Start a review session</h2>
      {#if api?.planReviewSession && candidates.length > 0}
        <button type="button" class="link fit" data-testid="session-fit" onclick={openPlan}>Plan by time…</button>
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
      {@render reading()}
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
      {@render reading()}
    </footer>
  {:else if phase === "active"}
    <h2>Review session</h2>
    <p class="pos" data-testid="session-position">{index + 1} of {queue.length}</p>
    <div class="meter" aria-hidden="true"><span style:width="{((index + 1) / queue.length) * 100}%"></span></div>
    <p class="clock" data-testid="session-timer" data-paused={paused}>
      <span class="now">{fmtClock(elapsed)}</span>{#if timed}<span class="of">{` of ${fmtClock(budget * 60)}`}</span>{/if}{#if paused}<span class="of">{" · paused"}</span>{/if}
    </p>
    {#if timed}
      <div class="meter time" class:over={timeUp} aria-hidden="true"><span style:width="{budgetShare(elapsed, budget) * 100}%"></span></div>
    {/if}
    {#if timeUp && !nudged}
      <p class="nudge" role="status" data-testid="session-timeup">
        Time's up. Wrap up this one, or keep going.
        <button type="button" class="link" onclick={() => (nudged = true)}>Keep going</button>
        <button type="button" class="link" onclick={() => void end()}>End session</button>
      </p>
    {/if}
    {#if currentRow}
      <p class="cur" data-testid="session-current" title={currentRow.title}>#{currentRow.number} {currentRow.title}</p>
      <p class="repo-line"><span class="repo">{currentRow.repo_full_name}</span>{#if estLabel(estimates[currentRow.node_id])}<span class="repo" aria-hidden="true">·</span><span class="repo" data-testid="session-est">{estLabel(estimates[currentRow.node_id])}</span>{/if}</p>
    {/if}
    <div class="session-actions">
      <button type="button" disabled={index === 0} onclick={() => land(index - 1)}>Previous</button>
      <button type="button" disabled={index >= queue.length - 1} onclick={() => land(index + 1)}>Next</button>
      <button type="button" onclick={() => void done()}>Done</button>
      <button type="button" onclick={() => mark("skipped")}>Skip</button>
      <button type="button" onclick={togglePause}>{paused ? "Resume" : "Pause"}</button>
      <button type="button" onclick={() => void end()}>End session</button>
    </div>
  {:else}
    <h2>Session summary</h2>
    <p data-testid="session-completed">Completed: {completed}</p>
    <p data-testid="session-skipped">Skipped: {skipped}</p>
    <p data-testid="session-total" class="muted">Time: {fmtSpent(elapsed)}{timed ? ` of ${budget} min` : ""}</p>
    {#if queue.length > 0}
      <ul class="plan summary" data-testid="session-spent-list">
        {#each queue as id (id)}
          {@const row = candidates.find((r) => r.node_id === id) ?? snap[id]}
          <li data-testid="session-spent" data-id={id} data-mark={marks[id] ?? "none"}>
            <span class="est">{marks[id] === undefined ? "–" : fmtSpent(spent[id] ?? 0)}</span>
            <span class="what">
              <span class="t" title={row?.title ?? id}>#{row?.number ?? "?"} {row?.title ?? id}</span>
              <span class="why">{marks[id] === "done" ? "Done" : marks[id] === "skipped" ? "Skipped" : "Not reached"}{#if estLabel(estimates[id]) && marks[id] !== undefined}{` · estimated ${estLabel(estimates[id])}`}{/if}</span>
            </span>
          </li>
        {/each}
      </ul>
    {/if}
    {#if recorded === "saved"}<p class="muted" data-testid="session-saved">Saved to your local history; later estimates adjust to your pace.</p>{/if}
    {#if recorded === "failed"}<p class="err" role="alert" data-testid="session-save-failed">Couldn't save this session to your history.</p>{/if}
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
  .repo-line { display: flex; gap: var(--s-2); min-width: 0; }
  .clock { font: var(--t-mono); font-variant-numeric: tabular-nums; }
  .clock .now { font-size: 1.4em; color: var(--text); }
  .clock .of { color: var(--muted); }
  .meter.time span { background: var(--primary); }
  .meter.time.over span { background: var(--fail-fg); }
  .nudge { padding: var(--s-2) var(--s-3); border: 1px solid var(--border-2); border-radius: var(--r-md); background: var(--surface); display: flex; flex-wrap: wrap; align-items: center; gap: var(--s-3); }
  .plan.summary li { grid-template-columns: 8ch minmax(0, 1fr); }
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
  /* Pinned to the bottom of the panel, just above Close, however short the list. */
  .foot { flex: none; display: flex; flex-wrap: wrap; align-items: center; gap: var(--s-2) var(--s-4); margin-top: auto; padding-bottom: var(--s-1); }
  .read { display: inline-flex; align-items: center; gap: var(--s-2); font: var(--t-chip); color: var(--text-2); cursor: pointer; }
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
