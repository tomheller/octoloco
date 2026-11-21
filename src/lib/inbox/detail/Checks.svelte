<script lang="ts">
  // Checks (U9 part 4, item 119; U12): the PR's stored check runs with name,
  // status and conclusion, failing first, then pending, then passing. Each
  // run's "Open in browser" button hands its URL to the opener; it is a
  // button, not a link, so the app window never navigates.
  import type { CheckRun } from "../../bindings";
  import { openExternal, type OpenUrl } from "../../opener";
  import DetailSection from "./DetailSection.svelte";
  import { GROUP_LABEL, checkGroups, checkUrl, checkWord } from "./checks";

  let {
    runs = [],
    headSha = null,
    prUrl = null,
    open = openExternal,
  }: { runs?: readonly CheckRun[]; headSha?: string | null; prUrl?: string | null; open?: OpenUrl } = $props();

  const groups = $derived(checkGroups(runs, headSha));
</script>

<DetailSection id="checks" title="Checks">
  {#if groups.length}
    {#each groups as g (g.group)}
      <div class="group" data-testid="check-group" data-group={g.group}>
        <h4>{GROUP_LABEL[g.group]} <span class="count">{g.runs.length}</span></h4>
        <ul class="checks">
          {#each g.runs as run (run.id)}
            {@const url = checkUrl(run, prUrl)}
            <li class="check" data-testid="check" data-id={run.id} data-group={g.group}>
              <span class="dot {g.group}" aria-hidden="true"></span>
              <span class="name" data-testid="check-name">{run.name}</span>
              {#if run.is_required}<span class="req" data-testid="check-required">Required</span>{/if}
              <span class="status" data-testid="check-status">{checkWord(run.status)}</span>
              <span class="conclusion" data-testid="check-conclusion">{checkWord(run.conclusion)}</span>
              {#if url}
                <button
                  type="button"
                  class="open"
                  data-testid="check-open"
                  data-url={url}
                  title={url}
                  onclick={(e) => {
                    e.preventDefault();
                    void open(url);
                  }}
                >Open in browser</button>
              {/if}
            </li>
          {/each}
        </ul>
      </div>
    {/each}
  {:else}
    <p class="none" data-testid="detail-checks-empty">No checks reported for this pull request.</p>
  {/if}
</DetailSection>

<style>
  .group + .group {
    margin-top: var(--s-3);
  }
  h4 {
    margin: 0 0 var(--s-2);
    font: var(--t-label);
    color: var(--text-2);
  }
  .count {
    color: var(--muted);
  }
  .checks {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .check {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--s-2);
    padding: var(--s-1) 0;
    font: var(--t-body);
  }
  .dot {
    width: 8px;
    height: 8px;
    border-radius: var(--r-pill);
    background: var(--neutral-bg);
  }
  .dot.failing {
    background: var(--fail-fg);
  }
  .dot.pending {
    background: var(--pending-fg);
  }
  .dot.passing {
    background: var(--ok-fg);
  }
  .name {
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .req {
    padding: 0 var(--s-2);
    border: 1px solid var(--border);
    border-radius: var(--r-pill);
    font: var(--t-chip);
    color: var(--muted);
  }
  .status,
  .conclusion {
    font: var(--t-chip);
    color: var(--muted);
  }
  .open {
    margin-left: auto;
    padding: 0;
    border: 0;
    background: none;
    font: var(--t-chip);
    color: var(--primary);
    cursor: pointer;
  }
  .open:hover {
    text-decoration: underline;
  }
  .none {
    margin: 0;
    color: var(--muted);
    font: var(--t-body);
  }
</style>
