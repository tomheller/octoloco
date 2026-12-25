<script lang="ts">
  // Overview (U9 part 2, item 117): the PR's header (repo#number, title, url as
  // text) and its stored summary: author, state, branches, labels and
  // description. Until get_pr_detail answers (or when it cannot), the header
  // comes from the inbox row and the summary fields are not shown.
  import type { InboxRow, PrSummary } from "../../bindings";
  import DetailSection from "./DetailSection.svelte";
  import WhyHere from "./WhyHere.svelte";
  import Icon from "../../shell/Icon.svelte";
  import Markdown from "../../ui/Markdown.svelte";
  import { isBlank } from "../../ui/markdown";
  import StatusGlyph from "../../ui/StatusGlyph.svelte";
  import { reasonChip } from "../viewModel";
  import { diffParts, estLabel } from "../rowMeta";

  let {
    row,
    summary = null,
    part = "all",
    onopen = null,
    reasons = null,
  }: {
    row: InboxRow;
    summary?: PrSummary | null;
    /** "head" is the header only, "facts" the summary section only (it lives in the Overview tab). */
    part?: "all" | "head" | "facts";
    /** Opens the PR's URL in the browser; without it the URL is plain text. */
    onopen?: ((url: string) => void) | null;
    /** Every reason the engine matched; when given, the head offers "Why is this here?". */
    reasons?: readonly string[] | null;
  } = $props();

  const head = $derived(summary ?? row);
  const chip = $derived(reasonChip(row.reason));
  const diff = $derived(diffParts(row.additions, row.deletions));
  const est = $derived(estLabel(row.est_min));
  const STATE: Record<string, string> = { OPEN: "Open", CLOSED: "Closed", MERGED: "Merged" };
  const stateLabel = $derived(
    summary ? (summary.is_draft && summary.state === "OPEN" ? "Draft" : (STATE[summary.state] ?? summary.state)) : "",
  );
</script>

{#if part !== "facts"}
<header class="head">
  <p class="ref">{head.repo_full_name}#{head.number}</p>
  {#if summary?.head_ref}
    <p class="refs">
      <span class="branch" title={summary.head_ref}>{summary.head_ref}</span>
      <Icon name="arrow" size={12} />
      <span class="branch" title={summary.base_ref ?? "?"}>{summary.base_ref ?? "?"}</span>
    </p>
  {/if}
  <h2 data-testid="detail-title" title={head.title}>{head.title}</h2>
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
  <p class="why" data-testid="detail-why">{chip.explanation}</p>
  {#if reasons}<WhyHere {row} {reasons} />{/if}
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
      <div class="fact"><dt>Author</dt>
      <dd data-testid="detail-author">{summary.author_login ?? "unknown"}</dd></div>
      <div class="fact"><dt>State</dt>
      <dd data-testid="detail-state" data-state={summary.is_draft ? "DRAFT" : summary.state}><span class="state s-{(summary.is_draft && summary.state === "OPEN" ? "DRAFT" : summary.state).toLowerCase()}">{stateLabel}</span></dd></div>
      {#if est}
        <div class="fact"><dt>Review time</dt>
        <dd data-testid="detail-est" title="Estimated from the reason and the size of the change">{est}</dd></div>
      {/if}
      <div class="fact"><dt>Branches</dt>
      <dd class="mono" data-testid="detail-branches">{summary.head_ref ?? "?"} → {summary.base_ref ?? "?"}</dd></div>
      <div class="fact"><dt>Labels</dt>
      <dd>
        {#if summary.labels.length}
          <ul class="labels" data-testid="detail-labels">
            {#each summary.labels as label (label)}<li>{label}</li>{/each}
          </ul>
        {:else}
          <span class="none" data-testid="detail-labels-none">None</span>
        {/if}
      </dd></div>
    </dl>
    {#if summary.body && !isBlank(summary.body)}
      <div data-testid="detail-body"><Markdown text={summary.body} open={async (u) => (onopen?.(u), true)} /></div>
    {:else}
      <p class="none" data-testid="detail-body-none">{summary.body === null ? "The description appears here after the next sync." : "No description."}</p>
    {/if}
  </DetailSection>
{/if}

<style>
  .head { padding-bottom: var(--s-4); }
  h2 {
    margin: 0 0 var(--s-3);
    font: var(--t-title);
    line-height: 1.3;
    text-wrap: pretty;
    overflow-wrap: break-word;
    /* A huge title takes at most four lines; the full text is in the tooltip. */
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 4;
    line-clamp: 4;
    overflow: hidden;
  }
  .ref, .url, .mono { font: var(--t-mono); }
  .ref { margin: 0 0 var(--s-1); color: var(--muted); overflow-wrap: anywhere; }
  /* Branch names can be very long: each pill shrinks and cuts with an ellipsis
     (the full name is in the tooltip and in the Branches fact), so the arrow
     and the base branch never get pushed onto a line of their own. */
  .refs {
    display: flex;
    align-items: center;
    gap: var(--s-1_5);
    min-width: 0;
    margin: 0 0 var(--s-2);
    color: var(--muted);
    font: var(--t-mono);
  }
  .refs :global(svg) { flex: none; }
  .branch {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    padding: 1px var(--s-2);
    border-radius: var(--r-xs);
    background: var(--neutral-bg);
    color: var(--neutral-fg);
  }
  .branch:last-child { flex: none; max-width: 40%; }
  .chips { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s-3); margin: 0 0 var(--s-3); }
  .rchip {
    display: inline-flex;
    align-items: center;
    gap: var(--s-1);
    padding: var(--s-1) var(--s-2);
    border-radius: var(--r-sm);
    font: var(--t-chip);
    font-weight: 600;
  }
  .size { font: var(--t-mono); }
  .add { color: var(--ok-fg); }
  .del { color: var(--fail-fg); }
  .why { margin: 0 0 var(--s-2); color: var(--text-2); font: var(--t-body); }
  .url { margin: 0; color: var(--muted); overflow-wrap: anywhere; }
  .link { color: var(--muted); text-decoration: none; cursor: pointer; }
  .link:hover { color: var(--text); text-decoration: underline; text-underline-offset: 2px; }

  /* Facts: flat, a quiet caption over the value, no box (DESIGN.md "PR detail"). */
  .facts {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--s-4) var(--s-5);
    margin: 0 0 var(--s-5);
  }
  .fact { min-width: 0; }
  dt {
    margin: 0 0 var(--s-1);
    font: var(--t-label);
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--muted);
  }
  dd { margin: 0; min-width: 0; font: var(--t-row); font-weight: 500; overflow-wrap: anywhere; }
  dd.mono { font: var(--t-mono); }
  .state { display: inline-block; padding: 1px var(--s-2); border-radius: var(--r-sm); font: var(--t-chip); font-weight: 600; background: var(--neutral-bg); color: var(--neutral-fg); }
  .state.s-open { background: var(--ok-bg); color: var(--ok-fg); }
  .state.s-merged { background: var(--done-bg); color: var(--merged-fg); }
  .state.s-closed { background: var(--fail-bg); color: var(--fail-fg); }
  .labels { display: flex; flex-wrap: wrap; gap: var(--s-1); margin: 0; padding: 0; list-style: none; }
  .labels li { padding: 1px var(--s-2); border: 1px solid var(--border-2); border-radius: var(--r-pill); font: var(--t-chip); font-weight: 500; }
  .none { margin: 0; color: var(--muted); }
  @container (max-width: 520px) {
    .facts { grid-template-columns: minmax(0, 1fr); }
  }
</style>
