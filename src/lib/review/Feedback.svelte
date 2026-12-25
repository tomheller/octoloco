<script lang="ts">
  // The feedback on my own PR as a checklist (U75): open threads first, then
  // those I ticked off or that are resolved.
  import type { ReviewThread_Serialize } from "../bindings";
  import Icon from "../shell/Icon.svelte";
  import { linesOf } from "./anchor";
  import { gist } from "./suggest";
  import { settled } from "./feedback";

  let { threads, at, onpick, ondone }: {
    /** In the order to work through them. */
    threads: readonly ReviewThread_Serialize[];
    /** The one being looked at. */
    at: string | null;
    onpick: (t: ReviewThread_Serialize) => void;
    ondone: (t: ReviewThread_Serialize, on: boolean) => void;
  } = $props();

  const open = $derived(threads.filter((t) => !settled(t)));
  const rest = $derived(threads.filter(settled));
  const place = (t: ReviewThread_Serialize) => {
    const l = linesOf(t.anchor);
    return `${t.path.split("/").pop()}${l ? `:${l.end.line}` : ""}`;
  };
</script>

{#snippet item(t: ReviewThread_Serialize)}
  <li class:on={t.id === at} data-testid="feedback" data-done={settled(t)}>
    <input type="checkbox" checked={settled(t)} disabled={t.resolved} aria-label="Done: {place(t)}" title={t.resolved ? "Resolved on GitHub" : "Ticks it off here. Nothing is sent."} onchange={(e) => ondone(t, e.currentTarget.checked)} />
    <button type="button" aria-current={t.id === at} title={t.path} onclick={() => onpick(t)}>
      <span class="where">{place(t)}{#if t.fresh}<span class="new" data-testid="feedback-new">New</span>{/if}{#if t.outdated}<span class="old">Outdated</span>{/if}{#if t.notes.some((n) => n.apply)}<span class="old">Suggestion</span>{/if}</span>
      <span class="text">{t.notes[0]?.author ?? "unknown"}: {gist(t.notes[0]?.body ?? "")}</span>
      {#if t.notes.length > 1}<span class="more"><Icon name="reply" size={11} />{t.notes.length - 1}</span>{/if}
    </button>
  </li>
{/snippet}

{#if open.length}
  <ul>{#each open as t (t.id)}{@render item(t)}{/each}</ul>
{:else}
  <p data-testid="feedback-none">{rest.length ? "All feedback is dealt with." : "No feedback on lines yet."}</p>
{/if}
{#if rest.length}
  <details>
    <summary>{rest.length} done</summary>
    <ul>{#each rest as t (t.id)}{@render item(t)}{/each}</ul>
  </details>
{/if}

<style>
  ul { margin: 0; padding: 0; list-style: none; }
  li { display: flex; align-items: flex-start; border-radius: var(--r-sm); }
  li:hover { background: var(--hover); }
  li.on { background: var(--sel); }
  input { flex: none; margin: 9px 0 0 var(--s-2); }
  button { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; padding: var(--s-1_5) var(--s-2); border: 0; background: none; color: var(--text); font: var(--t-body); text-align: left; cursor: pointer; }
  .where { display: flex; align-items: baseline; gap: var(--s-1_5); font: var(--t-mono); color: var(--muted); overflow-wrap: anywhere; }
  .old, .new { font: var(--t-chip); }
  .new { color: var(--needs-fg); }
  .text { overflow: hidden; display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; overflow-wrap: anywhere; }
  .more { display: inline-flex; align-items: center; gap: 2px; color: var(--muted); font: var(--t-chip); }
  details { margin-top: var(--s-2); padding-top: var(--s-2); border-top: 1px solid var(--border); }
  summary { padding: var(--s-1) var(--s-2); color: var(--text-2); cursor: pointer; }
  p { margin: 0; padding: var(--s-2); color: var(--muted); }
</style>
