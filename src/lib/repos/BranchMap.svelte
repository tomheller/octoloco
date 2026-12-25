<script lang="ts">
  // The branch map of one repo (U77): my open PRs and the clone's branches
  // along the default branch. It renders what is stored, then fetches in the
  // background (R4). It changes no branch: a click opens the PR, `r` its review.
  import { onMount } from "svelte";
  import type { Api } from "../api";
  import type { MapBranch_Serialize, MapError, MapPr, RepoMap_Serialize } from "../bindings";
  import { timeAgo } from "../inbox/detail/timeline";
  import { reasonChip } from "../inbox/viewModel";
  import Icon from "../shell/Icon.svelte";
  import Kbd from "../ui/Kbd.svelte";
  import { countOf, lanesIn, linePath, mapRows, type MapRow, type MapShow } from "./mapLayout";
  import { recall, remember } from "./listing";

  let { api, repo, now = Date.now(), onopen, onreview, onclose }: {
    api: Pick<Api, "repoMap" | "refreshRepoMap" | "onSyncDone">;
    repo: { repo_id: number; full_name: string };
    now?: number;
    onopen: (pr: MapPr) => void;
    onreview: (pr: MapPr) => void;
    onclose: () => void;
  } = $props();

  /** Fetched less than this long ago is new enough. */
  const FRESH_MS = 5 * 60_000;
  const W = 20;
  const H = 40;
  const SHOW: { value: MapShow; label: string }[] = [
    { value: "all", label: "All" },
    { value: "needs", label: "Needs me" },
    { value: "mine", label: "Mine" },
    { value: "local", label: "On this machine" },
  ];
  const WHY: Record<MapError | "Unknown", string> = {
    UnknownRepo: "This repo is not in Octoloco any more.",
    NotCloned: "This repo has no clone on this machine.",
    GitMissing: "git was not found, so the branches cannot be read.",
    Fetch: "GitHub could not be reached, so this may be out of date.",
    Git: "The clone's branches could not be read.",
    Database: "The map could not be read. Try again.",
    Unknown: "The map could not be read. Try again.",
  };

  let map = $state.raw<RepoMap_Serialize | null>(null);
  let problem = $state<string | null>(null);
  let fetching = $state(false);
  let show = $state<MapShow>(recall("octoloco.map.show", SHOW) as MapShow);
  let list = $state<HTMLElement>();
  let title = $state<HTMLElement>();
  let alive = true;

  const rows = $derived(map ? mapRows(map.branches, show) : []);
  const lanes = $derived(lanesIn(rows));

  async function refresh() {
    if (fetching) return;
    fetching = true;
    const r = await api.refreshRepoMap(repo.repo_id);
    if (!alive) return;
    fetching = false;
    if ("ok" in r) {
      map = r.ok;
      problem = null;
    } else problem = WHY[r.error];
  }
  onMount(() => {
    title?.focus();
    void api.repoMap(repo.repo_id).then((r) => {
      if (!alive) return;
      if (!("ok" in r)) {
        problem = WHY[r.error];
        return;
      }
      map = r.ok;
      const at = Date.parse(r.ok.fetched_at ?? "");
      if (r.ok.cloned && !(Date.now() - at < FRESH_MS)) void refresh();
    });
    // A review or a sync changes what the PRs need: read what is stored again.
    let unlisten: (() => void) | undefined;
    void api.onSyncDone(async () => {
      const r = await api.repoMap(repo.repo_id);
      // A fetch under way brings newer distances with it.
      if (alive && !fetching && "ok" in r) map = r.ok;
    }).then((u) => (alive ? (unlisten = u) : u())).catch(() => {});
    return () => {
      alive = false;
      unlisten?.();
    };
  });

  function onkeydown(e: KeyboardEvent) {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    const all = [...(list?.querySelectorAll<HTMLElement>("[data-pr]") ?? [])];
    const i = all.indexOf(document.activeElement as HTMLElement);
    if (e.key === "Escape") onclose();
    else if (e.key === "j" || e.key === "ArrowDown") all[Math.min(i + 1, all.length - 1)]?.focus();
    else if (e.key === "k" || e.key === "ArrowUp") all[Math.max(i - 1, 0)]?.focus();
    else if (e.key === "r" && i >= 0) {
      const pr = map?.branches.find((b) => b.id === all[i].dataset.pr)?.pr;
      if (pr) onreview(pr);
    } else return;
    e.preventDefault();
    e.stopPropagation();
  }

  const count = (n: number, one: string) => `${n.toLocaleString("en")} ${one}${n === 1 ? "" : "s"}`;
  function below(b: MapBranch_Serialize): string {
    const p = map?.branches.find((x) => x.id === b.parent);
    return p ? (p.pr ? `#${p.pr.number}` : p.name) : (map?.default_branch ?? "");
  }
</script>

{#snippet gutter(r: MapRow)}
  <svg class="g" width={lanes * W} height={H} viewBox="0 0 {lanes * W} {H}" aria-hidden="true">
    {#each r.lines as l}<path class:trunk={l.from[0] === 0} d={linePath(l, W, H)} />{/each}
    {#if r.kind === "branch"}
      <circle class:me={!!r.branch.pr?.needs_me} class:local={!r.branch.pr} cx={r.lane * W + W / 2} cy={H / 2} r="5" />
    {:else}
      <circle class="trunk" cx={W / 2} cy={H / 2} r={r.kind === "main" ? 6 : 3.5} />
    {/if}
  </svg>
{/snippet}

{#snippet chip(icon: string, tone: string, label: string, hint = "", small = false)}
  <span class="chip" class:small style="background: var(--{tone}-bg); color: var(--{tone}-fg)" title={hint || undefined}><Icon name={icon} size={12} /><span class="label">{label}</span></span>
{/snippet}

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section class="map" aria-labelledby="map-title" data-testid="branch-map" {onkeydown}>
  <div class="head">
    <button type="button" class="btn sm" data-testid="map-back" onclick={onclose}>Back to repos</button>
    <h2 id="map-title" tabindex="-1" bind:this={title}>{repo.full_name}</h2>
    {#if map?.cloned}
      <span class="sub" data-testid="map-fresh">{fetching ? "Fetching…" : map.fetched_at ? `Fetched ${timeAgo(map.fetched_at, Math.max(now, Date.parse(map.fetched_at)))}` : "Not fetched yet"}</span>
      <button type="button" class="btn sm" data-testid="map-fetch" disabled={fetching} onclick={refresh}>Fetch</button>
    {/if}
  </div>

  {#if problem}<p class="problem" role="alert"><Icon name="warn" size={14} />{problem}</p>{/if}
  {#if map}
    <div class="seg" role="group" aria-label="Show">
      {#each SHOW as s (s.value)}
        {#if map.cloned || s.value !== "local"}
          <button type="button" aria-pressed={show === s.value} data-testid="map-show-{s.value}" onclick={() => { show = s.value; remember("octoloco.map.show", s.value); }}>{s.label} <span class="n">{countOf(map.branches, s.value)}</span></button>
        {/if}
      {/each}
    </div>
    <ol bind:this={list}>
      {#each rows as r (r.key)}
        <li class:quiet={r.kind === "branch" && r.quiet} data-testid="map-row" data-kind={r.kind}>
          {@render gutter(r)}
          {#if r.kind === "main"}
            <span class="name main">{map.default_branch}</span>
          {:else if r.kind === "gap"}
            <span class="sub" title="Each merge counts as one change">{count(r.changes, "change")} earlier</span>
          {:else}
            {@const b = r.branch}
            {#if b.pr}
              {@const pr = b.pr}
              <button type="button" class="pr" data-pr={b.id} title="{pr.title} · {b.name}" onclick={() => onopen(pr)}>
                <span class="num">#{pr.number}</span> {pr.title}
              </button>
            {:else}
              <span class="name" title={b.name}>{b.name}</span>
            {/if}
            <span class="facts">
              {#if b.ahead !== null}<span class="sub extra">{count(b.ahead, "commit")}</span>{/if}
              {#if b.behind}<span class="sub">{b.behind.toLocaleString("en")} behind {below(b)}</span>{/if}
              {#if b.pr}
                {#if b.pr.needs_me}{@const c = reasonChip(b.pr.needs_me)}{@render chip(c.icon, c.tone, c.label, c.explanation)}{/if}
                {#if b.pr.draft}{@render chip("draft", "wait", "Draft")}{/if}
                {#if b.pr.conflict && b.pr.needs_me !== "MERGE_CONFLICT"}{@render chip("conflict", "fail", "Conflict")}{/if}
                {#if b.pr.ci_failing && b.pr.needs_me !== "CI_FAILING"}{@render chip("xc", "fail", "CI failing")}{/if}
                {#if b.pr.approved && b.pr.needs_me !== "READY_TO_MERGE"}{@render chip("cc", "ok", "Approved")}{/if}
                {#if !b.pr.mine && b.pr.author}<span class="sub extra">{b.pr.author}</span>{/if}
              {:else if b.old_pr}
                {@render chip(b.old_pr.merged ? "merged" : "closed", "neutral", `#${b.old_pr.number} ${b.old_pr.merged ? "merged" : "closed"}`)}
              {:else}
                <span class="sub">{b.base_only ? "Not one of your PRs" : "No PR"}</span>
              {/if}
              {#if b.folder}{@render chip(b.in_clone ? "folder" : "worktree", "neutral", b.in_clone ? "In your clone" : "Worktree", b.folder, true)}{/if}
            </span>
          {/if}
        </li>
      {/each}
    </ol>
    {#if countOf(map.branches, show) === 0}<p class="sub" data-testid="map-none">{show === "all" ? "No open PRs or branches of yours here." : "Nothing here matches."}</p>{/if}
    <p class="sub foot">
      Only PRs you are part of are shown.
      {#if !map.cloned}Clone this repo to see your local branches and how far each one is behind {map.default_branch}.{/if}
      {#if map.in_main}{map.in_main} local {map.in_main === 1 ? "branch" : "branches"} left out: all in {map.default_branch} already.{/if}
      {#if map.more}{map.more} more did not fit.{/if}
    </p>
    <p class="keys"><span><Kbd keys="j k" /> PR</span><span><Kbd keys="Enter" /> details</span><span><Kbd keys="r" /> review</span><span><Kbd keys="Esc" /> back</span></p>
  {:else if !problem}
    <p class="sub">Reading the branches…</p>
  {/if}
</section>

<style>
  .map { padding: var(--s-5) var(--s-7); font: var(--t-body); color: var(--text); max-width: 1100px; overflow: auto; }
  .head { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s-2) var(--s-3); margin-bottom: var(--s-4); }
  h2 { flex: 1; min-width: 0; margin: 0; font: var(--t-heading); font-size: 22px; overflow-wrap: anywhere; outline: none; }
  .sub { color: var(--muted); }
  .problem { display: flex; align-items: center; gap: var(--s-2); margin: 0 0 var(--s-3); color: var(--attn-fg); }
  .seg { display: inline-flex; border: 1px solid var(--border-2); border-radius: var(--r-md); overflow: hidden; margin-bottom: var(--s-3); }
  .seg button { height: 28px; padding: 0 var(--s-3); border: 0; border-left: 1px solid var(--border-2); background: var(--surface); color: var(--text-2); font: var(--t-chip); cursor: pointer; }
  .seg button:first-child { border-left: 0; }
  .seg button[aria-pressed="true"] { background: var(--sel); color: var(--text); font-weight: 600; }
  .n { color: var(--muted); }
  ol { container-type: inline-size; margin: 0; padding: var(--s-1) 0; list-style: none; border: 1px solid var(--border); border-radius: var(--r-lg); background: var(--surface); }
  li { display: flex; align-items: center; gap: var(--s-2); height: 40px; padding: 0 var(--s-4) 0 var(--s-2); }
  li:has(.pr):hover { background: var(--hover); }
  .g { flex: none; }
  .g path { fill: none; stroke: var(--primary); stroke-width: 2; }
  .g path.trunk { stroke: var(--border-2); }
  .g circle { fill: var(--surface); stroke: var(--primary); stroke-width: 2; }
  .g circle.me { fill: var(--primary); }
  .g circle.local { stroke: var(--muted); }
  .g circle.trunk { fill: var(--muted); stroke: none; }
  .pr, .name { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .pr { height: 30px; padding: 0 var(--s-1); border: 0; border-radius: var(--r-sm); background: none; color: var(--text); font: var(--t-body); font-weight: 500; text-align: left; cursor: pointer; }
  .num { font: var(--t-mono); color: var(--muted); }
  .name { padding: 0 var(--s-1); font: var(--t-mono); }
  .main { font-weight: 600; }
  .quiet .pr, .quiet .name { color: var(--muted); font-weight: 400; }
  /* Never cut: "41 behind" must not read as "1 behind". The title gives way. */
  .facts { flex: none; display: flex; align-items: center; gap: var(--s-2); white-space: nowrap; }
  .chip { display: inline-flex; align-items: center; gap: var(--s-1); padding: 2px 8px; border-radius: var(--r-pill); font: var(--t-chip); }
  @container (max-width: 760px) {
    .extra { display: none; }
    .small .label { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
  }
  @container (max-width: 480px) { .facts .sub { display: none; } }
  .foot { margin: var(--s-3) 0; }
  .keys { display: flex; flex-wrap: wrap; gap: var(--s-3); margin: 0; color: var(--muted); font: var(--t-chip); }
</style>
