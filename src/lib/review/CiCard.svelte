<script lang="ts">
  // What a failing check says about a line (U73).
  import type { CiNote } from "../bindings";
  import { openExternal, type OpenUrl } from "../opener";
  import Icon from "../shell/Icon.svelte";

  let { note, place = false, open = openExternal }: {
    note: CiNote;
    /** Say which lines, where they are not shown. */
    place?: boolean;
    open?: OpenUrl;
  } = $props();
  const url = $derived(note.url ?? null);
</script>

<article class="note" data-testid="ci-note" data-failure={note.failure}>
  <div class="note-head">
    <span class="kind" class:warning={!note.failure}><Icon name={note.failure ? "xc" : "warn"} size={14} /></span>
    <strong>{note.title || (note.failure ? "Check failed" : "Warning")}</strong>
    <span class="from">{note.check}{#if place} · {note.start === note.end ? `line ${note.start}` : `lines ${note.start} to ${note.end}`}{/if}</span>
    {#if url}
      <span class="acts"><button type="button" class="act" title={url} aria-label="Open the check on GitHub" onclick={() => void open(url)}><Icon name="open" size={12} /></button></span>
    {/if}
  </div>
  {#if note.message}<pre>{note.message}</pre>{/if}
</article>

<style>
  .kind { display: inline-flex; color: var(--fail-fg); }
  .kind.warning { color: var(--attn-fg); }
  .from { color: var(--muted); }
  pre { max-height: 240px; overflow: auto; margin: 0; font: var(--t-mono); white-space: pre-wrap; overflow-wrap: anywhere; }
</style>
