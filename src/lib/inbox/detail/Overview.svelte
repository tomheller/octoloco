<script lang="ts">
  // Overview (U9 part 2, item 117): the PR's header (repo#number, title, url as
  // text) and its stored summary: author, state, branches, labels and
  // description. Until get_pr_detail answers (or when it cannot), the header
  // comes from the inbox row and the summary fields are not shown.
  import type { InboxRow, PrSummary } from "../../bindings";
  import DetailSection from "./DetailSection.svelte";
  import Icon from "../../shell/Icon.svelte";
  import StatusGlyph from "../../ui/StatusGlyph.svelte";
  import { reasonChip } from "../viewModel";
  import { diffParts } from "../rowMeta";

  let {
    row,
    summary = null,
    part = "all",
    onopen = null,
  }: {
    row: InboxRow;
    summary?: PrSummary | null;
    /** "head" is the header only, "facts" the summary section only (it lives in the Overview tab). */
    part?: "all" | "head" | "facts";
    /** Opens the PR's URL in the browser; without it the URL is plain text. */
    onopen?: ((url: string) => void) | null;
  } = $props();

  const head = $derived(summary ?? row);
  const chip = $derived(reasonChip(row.reason));
  const diff = $derived(diffParts(row.additions, row.deletions));
  const STATE: Record<string, string> = { OPEN: "Open", CLOSED: "Closed", MERGED: "Merged" };
  const stateLabel = $derived(
    summary ? (summary.is_draft && summary.state === "OPEN" ? "Draft" : (STATE[summary.state] ?? summary.state)) : "",
  );
</script>

{#if part !== "facts"}
<header class="head">
  <p class="ref">
    {head.repo_full_name}#{head.number}
    {#if summary?.head_ref}
      <span aria-hidden="true">·</span> <span class="branch">{summary.head_ref}</span>
      <Icon name="arrow" size={12} /> <span class="branch">{summary.base_ref ?? "?"}</span>
    {/if}
  </p>
  <h2 data-testid="detail-title">{head.title}</h2>
  <div class="chips" data-testid="detail-chips">
    <span class="rchip" style:background="var({chip.bgToken})" style:color="var({chip.fgToken})" title={chip.explanation}>
      <Icon name={chip.icon} size={13} />{chip.label}
    </span>
    <StatusGlyph kind="ci" state={row.ci_state} label />
    <StatusGlyph kind="review" state={row.review_decision} label />
    {#if diff.add !== null}
      <span class="size"><span class="add">{diff.add}</span> <span class="del">{diff.del ?? ""}</span></span>
    {/if}
  </div>
  <p class="url" data-testid="detail-url">
    {#if onopen}
      <a href={head.url} class="link" title="Open in browser" onclick={(e) => { e.preventDefault(); onopen(head.url); }}>{head.url}</a>
    {:else}
      {head.url}
    {/if}
  </p>
</header>
{/if}

{#if summary && part !== "head"}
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
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--s-1_5);
  }
  .branch {
    padding: 0 var(--s-1_5);
    border-radius: var(--r-xs);
    background: var(--neutral-bg);
    color: var(--neutral-fg);
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--s-3);
    margin: 0 0 var(--s-2);
  }
  .rchip {
    display: inline-flex;
    align-items: center;
    gap: var(--s-1);
    padding: var(--s-1) var(--s-2);
    border-radius: var(--r-sm);
    font: var(--t-chip);
  }
  .size {
    font: var(--t-mono);
  }
  .add { color: var(--ok-fg); }
  .del { color: var(--fail-fg); }
  .ref {
    margin: 0 0 var(--s-1);
    color: var(--muted);
  }
  .url {
    margin: 0;
    color: var(--text-2);
    overflow-wrap: anywhere;
  }
  .link {
    color: var(--text-2);
    text-decoration: underline;
    text-underline-offset: 2px;
    cursor: pointer;
  }
  .link:hover {
    color: var(--text);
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
