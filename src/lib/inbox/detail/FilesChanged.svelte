<script lang="ts">
  // Files changed (U9 part 9, item 124): each stored changed file with its
  // path, +additions and -deletions, and a status word when it was added,
  // removed, renamed or copied. A truncated list says how many files are not
  // shown. The changes themselves are in the review view (U58).
  import type { PrFile } from "../../bindings";
  import DetailSection from "./DetailSection.svelte";
  import { RISK_LABEL, filesInsights, filesView, hiddenNote, statusWord } from "./files";

  let {
    files = [],
    total = null,
    truncated = false,
    onreview = null,
  }: { files?: readonly PrFile[]; total?: number | null; truncated?: boolean; onreview?: (() => void) | null } = $props();

  const view = $derived(filesView(files, total, truncated));
  const note = $derived(hiddenNote(view));
  const insights = $derived(filesInsights(view.files));
</script>

<DetailSection id="files" title="Files changed">
  {#if view.files.length}
    <p class="tally" data-testid="detail-files-tally">
      {view.files.length} file{view.files.length === 1 ? "" : "s"},
      <span class="add">+{view.additions}</span> <span class="del">-{view.deletions}</span>
      {#if onreview}<button type="button" class="btn sm" data-testid="files-review" onclick={onreview}>Review changes</button>{/if}
    </p>
    {#if insights.risks.length || insights.noTests}
      <ul class="flags" data-testid="detail-files-flags" aria-label="Worth a closer look">
        {#each insights.risks as r (r.kind)}
          <li class="flag" data-testid="files-risk" data-kind={r.kind} title={r.paths.join("\n")}>{RISK_LABEL[r.kind]} ({r.paths.length})</li>
        {/each}
        {#if insights.noTests}<li class="flag" data-testid="files-no-tests">Source changed, no test files</li>{/if}
      </ul>
    {/if}
    <ul class="files" data-testid="detail-files">
      {#each view.files as f, i (`${i}:${f.path}`)}
        {@const word = statusWord(f.status)}
        <li class="file" data-testid="file" data-path={f.path} data-status={f.status}>
          <span class="path" data-testid="file-path">{f.path}</span>
          {#if word}<span class="status" data-testid="file-status">{word}</span>{/if}
          <span class="add" data-testid="file-additions">+{f.additions}</span>
          <span class="del" data-testid="file-deletions">-{f.deletions}</span>
        </li>
      {/each}
    </ul>
    {#if note}<p class="note" data-testid="detail-files-hidden" data-hidden={view.hidden ?? ""}>{note}</p>{/if}
  {:else if note}
    <p class="none" data-testid="detail-files-hidden" data-hidden={view.hidden ?? ""}>{note}</p>
  {:else}
    <p class="none" data-testid="detail-files-empty">No changed files stored for this pull request.</p>
  {/if}
</DetailSection>

<style>
  .tally,
  .note {
    margin: 0 0 var(--s-2);
    font: var(--t-body);
    color: var(--muted);
  }
  .note {
    margin: var(--s-2) 0 0;
  }
  .files {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .file {
    display: flex;
    align-items: baseline;
    gap: var(--s-2);
    padding: var(--s-1) 0;
    font: var(--t-mono);
  }
  .path {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .status {
    font: var(--t-chip);
    color: var(--muted);
  }
  .add {
    color: var(--ok-fg);
  }
  .del {
    color: var(--fail-fg);
  }
  .none {
    margin: 0;
    color: var(--muted);
    font: var(--t-body);
  }
  .flags {
    display: flex;
    flex-wrap: wrap;
    gap: var(--s-2);
    margin: 0 0 var(--s-2);
    padding: 0;
    list-style: none;
  }
  .flag {
    padding: 2px var(--s-2);
    border-radius: var(--r-sm);
    background: var(--attn-bg);
    color: var(--attn-fg);
    font: var(--t-chip);
  }
</style>
