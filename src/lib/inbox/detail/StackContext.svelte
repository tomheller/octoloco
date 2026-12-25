<script lang="ts">
  // Stack context (U22). Shows the parent and child PRs of the open PR
  // when cached branch data identifies a stack: a parent is a cached PR in the
  // same repo whose head branch is this PR's base branch; a child is one whose
  // base branch is this PR's head branch. Nothing builds on a fork's branch. Only cached data is used: no
  // speculative matches, no remote calls. Renders nothing without a relation.
  import type { PrSummary } from "../../bindings";

  let {
    pr,
    cached,
    onopen = () => {},
  }: {
    pr: PrSummary;
    /** Cached PR summaries to look relations up in. */
    cached: PrSummary[];
    /** Called with the related PR's node id; the host opens it in the detail pane. */
    onopen?: (id: string) => void;
  } = $props();

  const others = $derived(
    cached.filter((c) => c.node_id !== pr.node_id && c.repo_full_name === pr.repo_full_name),
  );
  const parents = $derived(
    pr.base_ref ? others.filter((c) => c.head_ref === pr.base_ref && !c.is_fork) : [],
  );
  const children = $derived(
    pr.head_ref && !pr.is_fork ? others.filter((c) => c.base_ref === pr.head_ref) : [],
  );
  const sorted = (l: PrSummary[]) => [...l].sort((a, b) => a.number - b.number);
  const groups = $derived([
    { label: "Parent", list: sorted(parents) },
    { label: "Child", list: sorted(children) },
  ]);
</script>

{#if parents.length > 0 || children.length > 0}
  <section class="stack-context" aria-label="Stack">
    {#each groups as { label, list } (label)}
      {#each list as r (r.node_id)}
        <div class="stack-row" data-relation={label.toLowerCase()}>
          <span class="stack-label">{label}</span>
          <button type="button" class="stack-link" onclick={() => onopen(r.node_id)}>
            #{r.number} {r.title}
          </button>
          <span class="stack-status" data-testid="stack-status-{r.number}">{r.state}{r.ci_state ? ` · CI ${r.ci_state}` : ""}</span>
        </div>
      {/each}
    {/each}
  </section>
{/if}

<style>
  .stack-context { margin: 0 0 var(--s-4); border: 1px solid var(--border); border-radius: var(--r-lg); background: var(--surface); overflow: hidden; }
  .stack-row { display: flex; align-items: center; gap: var(--s-3); padding: var(--s-2) var(--s-4); border-bottom: 1px solid var(--border); font: var(--t-body); }
  .stack-row:last-child { border-bottom: 0; }
  .stack-label { font: var(--t-label); text-transform: uppercase; letter-spacing: 0.06em; color: var(--muted); min-width: 48px; }
  .stack-link { min-width: 0; flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; text-align: left; border: 0; background: none; color: var(--text); font: var(--t-row); cursor: pointer; padding: 0; }
  .stack-link:hover { text-decoration: underline; text-underline-offset: 2px; }
  .stack-status { font: var(--t-chip); color: var(--text-2); white-space: nowrap; }
</style>
