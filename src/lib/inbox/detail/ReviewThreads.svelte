<script lang="ts">
  // Review threads (U9 part 3, item 118; U12): each stored thread with its
  // place, resolved or unresolved state and its comments, oldest first. Its
  // "Open in browser" button hands the thread's URL to the opener; it is a
  // button, not a link, so the app window never navigates.
  import { untrack } from "svelte";
  import { newest } from "../../review/fresh";
  import CommentText from "../../review/CommentText.svelte";
  import type { Thread } from "../../bindings";
  import { openExternal, type OpenUrl } from "../../opener";
  import Avatar from "../../ui/Avatar.svelte";
  import { actorFromLogin } from "../../ui/avatar";
  import { fullTime, timeAgo } from "./timeline";
  import Icon from "../../shell/Icon.svelte";
  import DetailSection from "./DetailSection.svelte";
  import ReplyBox from "./ReplyBox.svelte";
  import type { Api } from "../../api";
  import { threadWhy } from "../../review/sendWords";
  import { threadPlace, threadUrl } from "./reviewers";

  let {
    threads: stored = [],
    total = null,
    prUrl = null,
    open = openExternal,
    now = Date.now(),
    prId = null,
    talk = null,
    shown = true,
    onseen,
  }: {
    threads?: readonly Thread[];
    /** How many GitHub has; the sync keeps the newest. */
    total?: number | null;
    prUrl?: string | null;
    open?: OpenUrl;
    now?: number;
    prId?: string | null;
    /** Answers and resolves threads on GitHub (U68); without it they are only shown. */
    talk?: Pick<Api, "sendReply" | "resolveThread" | "refresh"> | null;
    /** It is on the screen, so what is in it gets read (U81). */
    shown?: boolean;
    /** A thread was shown up to this time. */
    onseen?: (thread: string, at: string) => void;
  } = $props();

  /** Had something new when it came on the screen: marked until this is left. */
  let news = $state.raw<ReadonlySet<string>>(new Set());
  $effect(() => {
    const fresh = shown ? stored.filter((t) => t.fresh) : [];
    if (!fresh.length) return;
    const read = fresh.map((t) => ({ id: t.id, at: newest(t.comments.map((c) => c.created_at)) }));
    untrack(() => {
      news = new Set([...news, ...read.map((t) => t.id)]);
      for (const t of read) if (t.at) onseen?.(t.id, t.at);
    });
  });

  // What GitHub just took, shown until the sync brings it: the new list
  // replaces it.
  let told = $state.raw<{ from: readonly Thread[]; resolved: Record<string, boolean>; said: Record<string, Thread["comments"]> } | null>(null);
  const since = $derived(told?.from === stored ? told : null);
  const threads = $derived(
    since
      ? stored.map((t) => ({ ...t, is_resolved: since.resolved[t.id] ?? t.is_resolved, comments: [...t.comments, ...(since.said[t.id] ?? [])] }))
      : stored,
  );
  let replying = $state<string | null>(null);
  let busy = $state<string | null>(null);
  let problem = $state<{ id: string; why: string } | null>(null);
  function tell(resolved: Record<string, boolean>, said: Record<string, Thread["comments"]>) {
    told = { from: stored, resolved: { ...since?.resolved, ...resolved }, said: { ...since?.said, ...said } };
    void talk?.refresh();
  }
  async function reply(t: Thread, body: string): Promise<string | null> {
    if (!talk || !prId) return null;
    const r = await talk.sendReply(prId, t.id, body);
    if (!("ok" in r)) return threadWhy(r.error);
    const mine = { id: `sent-${t.id}-${t.comments.length}`, author_login: "You", body: body.trim(), url: null, created_at: new Date().toISOString() };
    tell({}, { [t.id]: [...(since?.said[t.id] ?? []), mine] });
    replying = null;
    return null;
  }
  async function resolve(t: Thread) {
    if (!talk || !prId || busy) return;
    busy = t.id;
    const r = await talk.resolveThread(prId, t.id, !t.is_resolved);
    busy = null;
    problem = "ok" in r ? null : { id: t.id, why: threadWhy(r.error) };
    if ("ok" in r) tell({ [t.id]: !t.is_resolved }, {});
  }

  // Sync stores at most this many characters of a comment (db/detail.rs).
  const PREVIEW = 280;
  const cut = (body: string) => [...body].length >= PREVIEW;
  const tidy = (body: string) => body.trim().replace(/\n{3,}/g, "\n\n");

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

<DetailSection id="threads" title="Review threads" hideTitle>
  {#if threads.length}
    <div class="bar">
      <p class="tally" data-testid="detail-threads-tally">
        {unresolved} unresolved, {threads.length - unresolved} resolved{#if total !== null && total > stored.length}. {total - stored.length} older on GitHub only{/if}
      </p>
      {#if unresolved > 0}
        <div class="nav">
          <button type="button" class="step" data-testid="thread-prev" onclick={() => jump(-1)}>Previous unresolved</button>
          <button type="button" class="step" data-testid="thread-next" onclick={() => jump(1)}>Next unresolved</button>
        </div>
      {/if}
    </div>
    <ul class="threads" data-testid="detail-threads" bind:this={list}>
      {#each threads as thread (thread.id)}
        {@const url = threadUrl(thread, prUrl)}
        <li
          class="thread"
          data-testid="thread"
          data-id={thread.id}
          data-resolved={thread.is_resolved ? "true" : "false"}
        >
          <!-- A resolved thread starts folded: it is history, not work. -->
          <details open={!thread.is_resolved || news.has(thread.id)}>
            <summary>
              <span class="chev" aria-hidden="true"><Icon name="chevron" size={14} /></span>
              <span class="place mono" title={threadPlace(thread)}>{threadPlace(thread)}</span>
              {#if news.has(thread.id)}<span class="new" data-testid="thread-new">New</span>{/if}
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
                  aria-label="Open in browser"
                  onclick={(e) => {
                    e.preventDefault();
                    void open(url);
                  }}
                ><Icon name="open" size={14} /></button>
              {/if}
            </summary>
            {#if thread.comments.length}
              <ol class="comments">
                {#each thread.comments as c (c.id)}
                  <li class="comment" data-testid="thread-comment" data-id={c.id}>
                    <Avatar actor={actorFromLogin(c.author_login)} size={24} />
                    <div class="said">
                      <div class="by">
                        <span class="who">{c.author_login ?? "unknown"}</span>
                        <time datetime={c.created_at} title={fullTime(c.created_at)}>{timeAgo(c.created_at, now)}</time>
                      </div>
                      <div class="body"><CommentText body={tidy(c.body ?? "")} cut={cut(c.body ?? "")} /></div>
                      {#if cut(c.body ?? "") && url}<p class="more">Shortened here. Open in browser to read it all.</p>{/if}
                    </div>
                  </li>
                {/each}
              </ol>
            {:else}
              <p class="none pad">No comments stored.</p>
            {/if}
            {#if talk && prId}
              <div class="talk">
                {#if problem?.id === thread.id}<p class="bad" role="alert">{problem.why}</p>{/if}
                {#if replying === thread.id}
                  <ReplyBox thread={thread.id} onsend={(b) => reply(thread, b)} onclose={() => (replying = null)} />
                {:else}
                  <div class="nav">
                    <button type="button" class="btn sm" data-testid="detail-reply" onclick={() => (replying = thread.id)}>Reply</button>
                    <button type="button" class="btn sm" data-testid="detail-resolve" disabled={busy === thread.id} onclick={() => void resolve(thread)}>{thread.is_resolved ? "Reopen" : "Resolve"}</button>
                  </div>
                {/if}
              </div>
            {/if}
          </details>
        </li>
      {/each}
    </ul>
  {:else}
    <p class="none" data-testid="detail-threads-empty">No review threads.</p>
  {/if}
</DetailSection>

<style>
  .bar { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: var(--s-2); margin: 0 0 var(--s-3); }
  .tally { margin: 0; font: var(--t-body); color: var(--muted); }
  .nav { display: flex; gap: var(--s-2); }
  .step { padding: var(--s-1) var(--s-3); border: 1px solid var(--border); border-radius: var(--r-md); background: transparent; color: var(--text-2); font: var(--t-chip); cursor: pointer; }
  .step:hover { background: var(--hover); }
  .threads,
  .comments { margin: 0; padding: 0; list-style: none; }
  .threads { display: flex; flex-direction: column; gap: var(--s-3); }
  .thread { border: 1px solid var(--border); border-radius: var(--r-lg); overflow: hidden; }
  .thread:focus-visible { outline: 2px solid var(--primary); outline-offset: 2px; }
  summary { display: flex; align-items: center; gap: var(--s-2); padding: var(--s-2) var(--s-3); background: var(--hover); cursor: pointer; list-style: none; }
  summary::-webkit-details-marker { display: none; }
  .chev { display: inline-flex; color: var(--muted); }
  details[open] .chev { transform: rotate(90deg); }
  /* A long path loses its start, never the file name and line. */
  .place { min-width: 0; margin-right: auto; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; direction: rtl; text-align: left; unicode-bidi: plaintext; }
  .mono { font: var(--t-mono); }
  .state,
  .new,
  .outdated { flex: none; padding: 1px var(--s-2); border-radius: var(--r-pill); font: var(--t-chip); background: var(--attn-bg); color: var(--attn-fg); }
  .new { background: var(--needs-bg); color: var(--needs-fg); }
  .state.resolved { background: var(--done-bg); color: var(--done-fg); }
  .outdated { background: var(--neutral-bg); color: var(--neutral-fg); }
  .open { flex: none; display: inline-flex; padding: var(--s-1); border: 0; border-radius: var(--r-sm); background: none; color: var(--muted); cursor: pointer; }
  .open:hover { color: var(--primary); }
  .comment { display: grid; grid-template-columns: 24px minmax(0, 1fr); gap: var(--s-3); padding: var(--s-3); font: var(--t-body); }
  .comment + .comment { border-top: 1px solid var(--border); }
  .by { display: flex; align-items: baseline; gap: var(--s-2); }
  .who { font-weight: 600; }
  time { font: var(--t-mono); font-size: 11.5px; color: var(--muted); }
  .body { margin: var(--s-1) 0 0; color: var(--text-2); }
  .more { margin: var(--s-1) 0 0; font: var(--t-chip); color: var(--muted); }
  .talk { padding: var(--s-2) var(--s-3) var(--s-3); border-top: 1px solid var(--border); }
  .bad { margin: 0 0 var(--s-2); color: var(--fail-fg); font: var(--t-body); }
  .none { margin: 0; color: var(--muted); font: var(--t-body); }
  .pad { padding: var(--s-3); }
</style>
