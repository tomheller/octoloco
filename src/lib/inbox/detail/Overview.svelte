<script lang="ts">
  // Overview (U9 part 2, item 117): the PR's header (repo#number, title, url as
  // text) and its stored summary: author, state, branches, labels and
  // description. Until get_pr_detail answers (or when it cannot), the header
  // comes from the inbox row and the summary fields are not shown.
  import type { InboxRow, PrSummary } from "../../bindings";
  import DetailSection from "./DetailSection.svelte";

  let { row, summary = null }: { row: InboxRow; summary?: PrSummary | null } = $props();

  const head = $derived(summary ?? row);
  const STATE: Record<string, string> = { OPEN: "Open", CLOSED: "Closed", MERGED: "Merged" };
  const stateLabel = $derived(
    summary ? (summary.is_draft && summary.state === "OPEN" ? "Draft" : (STATE[summary.state] ?? summary.state)) : "",
  );
</script>

<header class="head">
  <p class="ref">{head.repo_full_name}#{head.number}</p>
  <h2 data-testid="detail-title">{head.title}</h2>
  <p class="url" data-testid="detail-url">{head.url}</p>
</header>

{#if summary}
  <DetailSection id="overview" title="Overview">
    <dl class="facts">
      <dt>Author</dt>
      <dd data-testid="detail-author">{summary.author_login ?? "unknown"}</dd>
      <dt>State</dt>
      <dd data-testid="detail-state" data-state={summary.is_draft ? "DRAFT" : summary.state}>{stateLabel}</dd>
      <dt>Branches</dt>
      <dd class="mono" data-testid="detail-branches">{summary.head_ref ?? "?"} → {summary.base_ref ?? "?"}</dd>
      <dt>Labels</dt>
      <dd>
        {#if summary.labels.length}
          <ul class="labels" data-testid="detail-labels">
            {#each summary.labels as label (label)}<li>{label}</li>{/each}
          </ul>
        {:else}
          <span class="none" data-testid="detail-labels-none">None</span>
        {/if}
      </dd>
    </dl>
    {#if summary.body && summary.body.trim() !== ""}
      <p class="body" data-testid="detail-body">{summary.body}</p>
    {:else}
      <p class="none" data-testid="detail-body-none">No description.</p>
    {/if}
  </DetailSection>
{/if}

<style>
  .head {
    padding-bottom: var(--s-4);
  }
  h2 {
    margin: 0 0 var(--s-2);
    font: var(--t-title);
  }
  .ref,
  .url,
  .mono {
    font: var(--t-mono);
  }
  .ref {
    margin: 0 0 var(--s-1);
    color: var(--muted);
  }
  .url {
    margin: 0;
    color: var(--text-2);
    overflow-wrap: anywhere;
  }
  .facts {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: var(--s-2) var(--s-4);
    margin: 0 0 var(--s-4);
    font: var(--t-body);
  }
  dt {
    color: var(--muted);
  }
  dd {
    margin: 0;
    min-width: 0;
  }
  .labels {
    display: flex;
    flex-wrap: wrap;
    gap: var(--s-1);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .labels li {
    padding: 0 var(--s-2);
    border: 1px solid var(--border);
    border-radius: var(--r-pill);
    font: var(--t-chip);
  }
  .body {
    margin: 0;
    font: var(--t-body);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .none {
    margin: 0;
    color: var(--muted);
  }
</style>
