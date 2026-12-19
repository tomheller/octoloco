<script lang="ts">
  // Review threads (U9 part 3, item 118; U12): each stored thread with its
  // place, resolved or unresolved state and its comments, oldest first. Its
  // "Open in browser" button hands the thread's URL to the opener; it is a
  // button, not a link, so the app window never navigates.
  import type { Thread } from "../../bindings";
  import { openExternal, type OpenUrl } from "../../opener";
  import DetailSection from "./DetailSection.svelte";
  import { threadPlace, threadUrl } from "./reviewers";

  let {
    threads = [],
    prUrl = null,
    open = openExternal,
  }: { threads?: readonly Thread[]; prUrl?: string | null; open?: OpenUrl } = $props();

  const unresolved = $derived(threads.filter((t) => !t.is_resolved).length);

  // Next unresolved: moves focus to the thread after the current one (wrapping),
  // counting only unresolved threads.
  let list: HTMLElement | undefined = $state();
  let at = $state(-1);
  function jump(step: 1 | -1) {
    const open = threads.filter((t) => !t.is_resolved);
    if (open.length === 0 || !list) return;
    at = (((at + step) % open.length) + open.length) % open.length;
    const el = [...list.querySelectorAll<HTMLElement>("[data-testid='thread']")].find((n) => n.dataset.id === open[at].id);
    if (!el) return;
    el.setAttribute("tabindex", "-1");
    el.focus();
    el.scrollIntoView?.({ block: "nearest" });
  }
</script>

<DetailSection id="threads" title="Review threads">
  {#if threads.length}
    <p class="tally" data-testid="detail-threads-tally">
      {unresolved} unresolved, {threads.length - unresolved} resolved
    </p>
    {#if unresolved > 0}
      <div class="nav">
        <button type="button" class="open" data-testid="thread-prev" onclick={() => jump(-1)}>Previous unresolved</button>
        <button type="button" class="open" data-testid="thread-next" onclick={() => jump(1)}>Next unresolved</button>
      </div>
    {/if}
    <ul class="threads" data-testid="detail-threads" bind:this={list}>
      {#each threads as thread (thread.id)}
        {@const url = threadUrl(thread, prUrl)}
        <li
          class="thread"
          data-testid="thread"
          data-id={thread.id}
          data-resolved={thread.is_resolved ? "true" : "false"}
        >
          <div class="top">
            <span class="place mono">{threadPlace(thread)}</span>
            <span
              class="state"
              class:resolved={thread.is_resolved}
              data-testid="thread-state"
            >{thread.is_resolved ? "Resolved" : "Unresolved"}</span>
            {#if thread.is_outdated}<span class="outdated" data-testid="thread-outdated">Outdated</span>{/if}
            {#if url}
              <button
                type="button"
                class="open"
                data-testid="thread-open"
                data-url={url}
                title={url}
                onclick={(e) => {
                  e.preventDefault();
                  void open(url);
                }}
              >Open in browser</button>
            {/if}
          </div>
          {#if thread.comments.length}
            <ol class="comments">
              {#each thread.comments as c (c.id)}
                <li class="comment" data-testid="thread-comment" data-id={c.id}>
                  <span class="who">{c.author_login ?? "unknown"}</span>
                  <p class="body">{c.body ?? ""}</p>
                </li>
              {/each}
            </ol>
          {:else}
            <p class="none">No comments stored.</p>
          {/if}
        </li>
      {/each}
    </ul>
  {:else}
    <p class="none" data-testid="detail-threads-empty">No review threads.</p>
  {/if}
</DetailSection>

<style>
  .tally {
    margin: 0 0 var(--s-3);
    font: var(--t-body);
    color: var(--muted);
  }
  .threads,
  .comments {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .thread {
    padding: var(--s-3) 0;
    border-bottom: 1px solid var(--border);
  }
  .top {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--s-2);
    margin-bottom: var(--s-2);
  }
  .mono {
    font: var(--t-mono);
    overflow-wrap: anywhere;
  }
  .state,
  .outdated {
    padding: 0 var(--s-2);
    border-radius: var(--r-pill);
    font: var(--t-chip);
    background: var(--attn-bg);
  }
  .state.resolved {
    background: var(--done-bg);
  }
  .outdated {
    background: var(--neutral-bg);
  }
  .open {
    margin-left: auto;
    padding: 0;
    border: 0;
    background: none;
    font: var(--t-chip);
    color: var(--primary);
    cursor: pointer;
  }
  .open:hover {
    text-decoration: underline;
  }
  .comment {
    padding: var(--s-1) 0;
    font: var(--t-body);
  }
  .who {
    color: var(--text-2);
  }
  .body {
    margin: 0;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .none {
    margin: 0;
    color: var(--muted);
    font: var(--t-body);
  }
  .nav { display: flex; gap: var(--s-2); margin: 0 0 var(--s-2); }
</style>
