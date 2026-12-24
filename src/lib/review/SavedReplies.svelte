<script lang="ts">
  // The saved replies (U69): pick one to put it in the comment, keep the
  // comment being written, or remove one.
  import { onMount } from "svelte";
  import Icon from "../shell/Icon.svelte";
  import Popover from "../ui/Popover.svelte";
  import { findReplies, loadReplies, storeReplies, withReply } from "./savedReplies";

  let {
    anchor,
    current,
    onpick,
    onclose,
  }: {
    anchor: HTMLElement | null | undefined;
    /** What is written so far, to keep. */
    current: string;
    onpick: (text: string) => void;
    onclose: () => void;
  } = $props();

  let list = $state(loadReplies());
  let q = $state("");
  let at = $state(0);
  let failed = $state(false);
  let input: HTMLInputElement | undefined = $state();
  const found = $derived(findReplies(list, q));
  const fresh = $derived(current.trim() !== "" && !list.includes(current.trim()));

  function keep(next: string[]) {
    failed = !storeReplies(next);
    if (!failed) list = next;
  }
  function onkeydown(e: KeyboardEvent) {
    if (e.isComposing) return;
    if (e.key === "ArrowDown") at = Math.min(at + 1, found.length - 1);
    else if (e.key === "ArrowUp") at = Math.max(at - 1, 0);
    else if (e.key === "Enter") {
      if (found[at]) onpick(found[at]);
    } else return;
    e.preventDefault();
    e.stopPropagation();
  }
  onMount(() => input?.focus());
</script>

<Popover {anchor} label="Saved replies" {onclose}>
  <div class="replies" data-testid="saved-replies">
    {#if list.length}
      <input type="search" placeholder="Find a reply" aria-label="Find a reply" bind:value={q} bind:this={input} oninput={() => (at = 0)} {onkeydown} />
      <ul>
        {#each found as r, i (r)}
          <li class:on={i === at}>
            <button type="button" class="pick" title={r} onclick={() => onpick(r)}>{r}</button>
            <button type="button" class="del" aria-label="Remove: {r.slice(0, 40)}" title="Remove" onclick={() => keep(list.filter((x) => x !== r))}><Icon name="trash" size={14} /></button>
          </li>
        {/each}
      </ul>
      {#if !found.length}<p>No reply matches.</p>{/if}
    {:else}
      <p>Nothing saved yet. Write a comment, then save it here to use it again.</p>
    {/if}
    {#if failed}<p class="bad" role="alert">That could not be saved.</p>{/if}
    <button type="button" class="btn sm" data-testid="keep-reply" disabled={!fresh} onclick={() => keep(withReply(list, current))}>Save this comment as a reply</button>
  </div>
</Popover>

<style>
  .replies { width: min(380px, calc(100vw - 48px)); display: flex; flex-direction: column; gap: var(--s-2); padding: var(--s-1); }
  input { height: 28px; padding: 0 var(--s-2); border: 1px solid var(--border-2); border-radius: var(--r-sm); background: var(--surface); color: var(--text); font: var(--t-body); }
  ul { max-height: 240px; overflow: auto; margin: 0; padding: 0; list-style: none; }
  li { display: flex; border-radius: var(--r-sm); }
  li.on, li:hover { background: var(--hover); }
  .pick { flex: 1; min-width: 0; padding: var(--s-1_5) var(--s-2); border: 0; background: none; color: var(--text); font: var(--t-body); text-align: left; cursor: pointer; overflow: hidden; display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; }
  .del { flex: none; padding: 0 var(--s-2); border: 0; background: none; color: var(--muted); cursor: pointer; }
  .del:hover { color: var(--fail-fg); }
  p { margin: 0; padding: var(--s-1) var(--s-2); color: var(--muted); }
  .bad { color: var(--fail-fg); }
</style>
