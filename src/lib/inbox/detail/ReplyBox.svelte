<script module lang="ts">
  /** Words not sent yet, by thread or PR: leaving the tab or the PR keeps them. */
  const typed = new Map<string, string>();
  export const hasWords = (id: string) => !!typed.get(id)?.trim();
</script>

<script lang="ts">
  // Answering a review thread (U68), or the conversation (U80). It goes out at once.
  import { onMount, untrack } from "svelte";
  import Kbd from "../../ui/Kbd.svelte";

  let {
    thread,
    comment = false,
    onsend,
    onsent,
    onclose,
  }: {
    thread: string;
    /** A general comment, not an answer to a thread. */
    comment?: boolean;
    /** Resolves with why it was not sent, or null. */
    onsend: (body: string) => Promise<string | null>;
    /** It went out, and its words are forgotten here. */
    onsent?: () => void;
    onclose: () => void;
  } = $props();

  const id = untrack(() => thread);
  let body = $state(typed.get(id) ?? "");
  let busy = $state(false);
  let why = $state<string | null>(null);
  let el: HTMLTextAreaElement | undefined = $state();

  async function send() {
    if (busy || !body.trim()) return;
    busy = true;
    why = await onsend(body);
    busy = false;
    if (why !== null) return;
    typed.delete(id);
    onsent?.();
  }
  onMount(() => el?.focus());
</script>

<form onsubmit={(e) => { e.preventDefault(); void send(); }} data-testid="reply-box">
  <textarea rows="3" aria-label={comment ? "Your comment" : "Your reply"} placeholder={comment ? "Write a comment. Markdown works." : "Write a reply. Markdown works."} bind:value={body} bind:this={el} disabled={busy}
    oninput={() => typed.set(id, body)}
    onkeydown={(e) => {
      if (e.isComposing) return;
      if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) { e.preventDefault(); void send(); }
      else if (e.key === "Escape") { e.preventDefault(); onclose(); }
    }}></textarea>
  {#if why}<p role="alert">{why}</p>{/if}
  <div class="foot">
    <span><Kbd keys="Ctrl Enter" /> to send</span>
    <button type="button" class="btn sm" onclick={() => { typed.delete(id); onclose(); }}>Cancel</button>
    <button type="submit" class="btn sm primary" data-testid="reply-send" disabled={busy || !body.trim()}>{busy ? "Sending…" : comment ? "Send comment" : "Send reply"}</button>
  </div>
</form>

<style>
  form { display: flex; flex-direction: column; gap: var(--s-2); }
  textarea { width: 100%; padding: var(--s-2); border: 1px solid var(--border-2); border-radius: var(--r-sm); background: var(--surface); color: var(--text); font: var(--t-body); resize: vertical; }
  p { margin: 0; color: var(--fail-fg); font: var(--t-body); }
  .foot { display: flex; align-items: center; gap: var(--s-2); }
  .foot span { margin-right: auto; color: var(--muted); font: var(--t-chip); }
</style>
