<script lang="ts">
  // One status shape, never colour alone: CI, review decision, or PR state.
  import Icon from "../shell/Icon.svelte";
  import { ciGlyph, reviewGlyph, type Glyph } from "../inbox/rowMeta";

  let {
    kind,
    state,
    size = 14,
    label = false,
  }: {
    kind: "ci" | "review" | "pr";
    /** ci: SUCCESS|FAILURE|ERROR|PENDING|null · review: APPROVED|CHANGES_REQUESTED|REVIEW_REQUIRED · pr: OPEN|DRAFT|MERGED|CLOSED */
    state: string | null | undefined;
    size?: number;
    /** Show the text beside the shape. */
    label?: boolean;
  } = $props();

  const PR: Record<string, Glyph> = {
    OPEN: { state: "open", icon: "cc", label: "Open", tone: "ok" },
    DRAFT: { state: "draft", icon: "draft", label: "Draft", tone: "wait" },
    MERGED: { state: "merged", icon: "merged", label: "Merged", tone: "neutral" },
    CLOSED: { state: "closed", icon: "closed", label: "Closed", tone: "fail" },
  };

  const g = $derived.by((): Glyph | null => {
    if (kind === "ci") return ciGlyph(state);
    if (kind === "review") return reviewGlyph(state);
    return (state && PR[state]) || null;
  });
</script>

{#if g}
  <span class="glyph tone-{g.tone}" data-kind={kind} data-state={g.state} title={g.label}>
    <Icon name={g.icon} size={size} />
    {#if label}<span class="text">{g.label}</span>{:else}<span class="sr">{g.label}</span>{/if}
  </span>
{/if}

<style>
  .glyph {
    display: inline-flex;
    align-items: center;
    gap: var(--s-1);
    font: var(--t-chip);
  }
  .tone-ok { color: var(--ok-fg); }
  .tone-fail { color: var(--fail-fg); }
  .tone-wait { color: var(--wait-fg); }
  .tone-attn { color: var(--attn-fg); }
  .tone-neutral { color: var(--muted); }
  .sr {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
