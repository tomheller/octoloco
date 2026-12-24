<script lang="ts">
  // Writing or changing a comment (U62). What was typed is never lost: leaving
  // the file or the view keeps it as a waiting comment; only Cancel drops it.
  import { onDestroy, onMount, untrack } from "svelte";
  import Kbd from "../ui/Kbd.svelte";

  let {
    place,
    text = "",
    unsaved = false,
    onsave,
    oncancel,
  }: {
    place: string;
    text?: string;
    /** `text` was typed before but could not be kept yet. */
    unsaved?: boolean;
    /** Resolves false when it could not be kept. */
    onsave: (body: string) => Promise<boolean>;
    oncancel: () => void;
  } = $props();

  const first = untrack(() => (unsaved ? "" : text));
  // Kept from the start: the parent may have moved on when this is destroyed.
  const keep = untrack(() => onsave);
  let body = $state(untrack(() => text));
  let busy = $state(false);
  let failed = $state(false);
  let settled = false;
  const ready = $derived(body.trim() !== "");

  async function save() {
    if (!ready || busy) return;
    busy = true;
    settled = true;
    failed = !(await onsave(body));
    settled = !failed;
    busy = false;
  }
  function cancel() {
    settled = true;
    oncancel();
  }
  function onkeydown(e: KeyboardEvent) {
    if (e.isComposing) return;
    if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      void save();
    } else if (e.key === "Escape") {
      // Never the whole view, and never words already written.
      e.preventDefault();
      if (body.trim() === first.trim()) cancel();
    }
  }

  let el: HTMLTextAreaElement | undefined = $state();
  onMount(() => {
    el?.focus();
    el?.closest("form")?.scrollIntoView?.({ block: "nearest" });
  });
  onDestroy(() => {
    if (!settled && ready && body.trim() !== first.trim()) void keep(body);
  });
</script>

<form class="note composer" data-testid="composer" onsubmit={(e) => { e.preventDefault(); void save(); }}>
  <div class="note-head"><strong>{place}</strong></div>
  <textarea rows="3" aria-label="Comment on: {place}" placeholder="Write a comment. Markdown works." bind:value={body} bind:this={el} {onkeydown}></textarea>
  <div class="note-foot">
    {#if failed}<span class="bad" role="alert">That could not be saved. Try again.</span>{:else}<span class="hint"><Kbd keys="Ctrl Enter" /> to save</span>{/if}
    <button type="button" class="btn sm" onclick={cancel}>Cancel</button>
    <button type="submit" class="btn sm primary" data-testid="composer-save" disabled={!ready || busy}>{first ? "Save" : "Add comment"}</button>
  </div>
</form>

<style>
  textarea { display: block; width: 100%; min-height: 72px; padding: var(--s-2); border: 1px solid var(--border-2); border-radius: var(--r-sm); background: var(--surface); color: var(--text); font: var(--t-body); resize: vertical; }
  .hint { margin-right: auto; color: var(--muted); }
  .bad { margin-right: auto; color: var(--fail-fg); }
</style>
