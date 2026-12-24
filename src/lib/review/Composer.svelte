<script lang="ts">
  // Writing or changing a comment (U62). What was typed is never lost: leaving
  // the file or the view keeps it as a waiting comment; only Cancel drops it.
  import { onDestroy, onMount, tick, untrack } from "svelte";
  import Kbd from "../ui/Kbd.svelte";
  import SavedReplies from "./SavedReplies.svelte";
  import { hasSuggestion, partsOf, sameLines, suggestionOf } from "./suggest";

  let {
    place,
    text = "",
    unsaved = false,
    target,
    add = "Add comment",
    second,
    onsave,
    oncancel,
  }: {
    place: string;
    text?: string;
    /** `text` was typed before but could not be kept yet. */
    unsaved?: boolean;
    /** The lines a suggestion would replace (U66); null where GitHub takes none, left out when not about lines. */
    target?: readonly string[] | null;
    /** What the main button says for a new comment. */
    add?: string;
    /** Another way to finish: resolves with why it failed, or null. */
    second?: { label: string; title: string; run: (body: string) => Promise<string | null> };
    /** Resolves false when it could not be kept. */
    onsave: (body: string) => Promise<boolean>;
    oncancel: () => void;
  } = $props();

  const first = untrack(() => (unsaved ? "" : text));
  // Kept from the start: the parent may have moved on when this is destroyed.
  const keep = untrack(() => onsave);
  let body = $state(untrack(() => text));
  let busy = $state(false);
  let why = $state<string | null>(null);
  let picking = $state(false);
  let pickButton: HTMLElement | undefined = $state();
  let settled = false;
  const parts = $derived(partsOf(body));
  const suggests = $derived(hasSuggestion(body));
  /** A suggestion that changes nothing yet. */
  const same = $derived(!!target && parts.some((p) => "suggestion" in p && sameLines(p.suggestion, target)));
  /** There are words of the user's own in it. */
  const typed = $derived(body.trim() !== "" && !(same && parts.length === 1));
  const ready = $derived(typed && !same);

  async function suggest() {
    if (!target || suggests || busy) return;
    const before = body.trim() ? `${body.trimEnd()}\n\n` : "";
    const block = suggestionOf(target);
    body = before + block;
    await tick();
    // The lines are selected, so typing replaces them.
    const from = before.length + block.indexOf("\n") + 1;
    el?.focus();
    el?.setSelectionRange(from, Math.max(from, before.length + block.lastIndexOf("\n")));
  }

  async function finish(run: (body: string) => Promise<string | null>) {
    if (!ready || busy) return;
    busy = true;
    settled = true;
    why = await run(body);
    settled = why === null;
    busy = false;
  }
  const save = () => finish(async (b) => ((await onsave(b)) ? null : "That could not be saved. Try again."));
  async function insert(text: string) {
    picking = false;
    const [a, b] = [el?.selectionStart ?? body.length, el?.selectionEnd ?? body.length];
    body = body.slice(0, a) + text + body.slice(b);
    await tick();
    el?.focus();
    el?.setSelectionRange(a + text.length, a + text.length);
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
    } else if (e.key.toLowerCase() === "g" && (e.ctrlKey || e.metaKey) && target !== undefined) {
      e.preventDefault();
      void suggest();
    } else if (e.key === "." && (e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      picking = true;
    } else if (e.key === "Escape") {
      // Never the whole view, and never words already written.
      e.preventDefault();
      if (!typed || body.trim() === first.trim()) cancel();
    }
  }

  let el: HTMLTextAreaElement | undefined = $state();
  onMount(() => {
    el?.focus();
    el?.closest("form")?.scrollIntoView?.({ block: "nearest" });
  });
  onDestroy(() => {
    if (!settled && typed && body.trim() !== first.trim()) void keep(body);
  });
</script>

<form class="note composer" data-testid="composer" onsubmit={(e) => { e.preventDefault(); void save(); }}>
  <div class="note-head">
    <strong>{place}</strong>
    <span class="acts">
      <button type="button" class="act" data-testid="open-replies" title="Saved replies (Ctrl .)" aria-expanded={picking} bind:this={pickButton} onclick={() => (picking = !picking)}>Saved replies</button>
      {#if target !== undefined}
        <button type="button" class="act" data-testid="suggest" disabled={!target || suggests}
          title={!target ? "GitHub can only change lines of the new version" : suggests ? "There is a suggestion in it already" : "Put the lines in the comment, to change them (Ctrl G)"}
          onclick={() => void suggest()}>Suggest a change</button>
      {/if}
    </span>
  </div>
  <textarea class:code={suggests} rows={suggests ? Math.min(16, body.split("\n").length + 1) : 3} aria-label="Comment on: {place}" placeholder="Write a comment. Markdown works." bind:value={body} bind:this={el} {onkeydown}></textarea>
  <div class="note-foot">
    {#if why}<span class="bad" role="alert">{why}</span>{:else if same}<span class="hint">Change the suggested lines first</span>{:else}<span class="hint"><Kbd keys="Ctrl Enter" /> to save</span>{/if}
    <button type="button" class="btn sm" onclick={cancel}>Cancel</button>
    {#if second}<button type="button" class="btn sm" data-testid="composer-second" title={second.title} disabled={!ready || busy} onclick={() => void finish(second.run)}>{second.label}</button>{/if}
    <button type="submit" class="btn sm primary" data-testid="composer-save" disabled={!ready || busy}>{first ? "Save" : add}</button>
  </div>
</form>
{#if picking}
  <SavedReplies anchor={pickButton} current={body} onpick={(t) => void insert(t)} onclose={() => { picking = false; el?.focus(); }} />
{/if}

<style>
  textarea { display: block; width: 100%; min-height: 72px; padding: var(--s-2); border: 1px solid var(--border-2); border-radius: var(--r-sm); background: var(--surface); color: var(--text); font: var(--t-body); resize: vertical; }
  textarea.code { font: var(--t-mono); line-height: 1.5; tab-size: 4; }
  .hint { margin-right: auto; color: var(--muted); }
  .bad { margin-right: auto; color: var(--fail-fg); }
</style>
