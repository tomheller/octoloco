<script lang="ts">
  // What people wrote about the PR as a whole (U78): review summaries and
  // general comments, oldest first. Comments on lines are threads. I can add
  // one (U80), and those I have not read yet are marked (U81).
  import { untrack } from "svelte";
  import type { Said, Talk } from "../bindings";
  import { fullTime, timeAgo } from "../inbox/detail/timeline";
  import { openExternal, type OpenUrl } from "../opener";
  import Icon from "../shell/Icon.svelte";
  import Avatar from "../ui/Avatar.svelte";
  import { actorFromLogin } from "../ui/avatar";
  import Markdown from "../ui/Markdown.svelte";
  import ReplyBox, { hasWords } from "../inbox/detail/ReplyBox.svelte";
  import { newest } from "./fresh";

  let {
    talk,
    prId = "",
    shown = true,
    now = Date.now(),
    open = openExternal,
    oncomment,
    onseen,
  }: {
    talk: Talk;
    prId?: string;
    /** It is on the screen, so what is in it gets read. */
    shown?: boolean;
    now?: number;
    open?: OpenUrl;
    /** Sends a general comment; resolves with why it was not sent, or null. */
    oncomment?: (body: string) => Promise<string | null>;
    /** Everything up to this time was shown. */
    onseen?: (at: string) => void;
  } = $props();

  /** New when it came on the screen: marked until this is left. */
  let news = $state.raw<ReadonlySet<string>>(new Set());
  $effect(() => {
    const fresh = shown ? talk.said.filter((s) => s.fresh) : [];
    if (!fresh.length) return;
    const at = newest(fresh.map((s) => s.at));
    untrack(() => {
      news = new Set([...news, ...fresh.map((s) => s.id)]);
      if (at) onseen?.(at);
    });
  });
  const firstNew = $derived(talk.said.find((s) => news.has(s.id))?.id ?? null);
  let list: HTMLElement | undefined = $state();
  function toFirst() {
    const el = [...(list?.querySelectorAll<HTMLElement>("li[data-id]") ?? [])].find((n) => n.dataset.id === firstNew);
    el?.focus();
    el?.scrollIntoView?.({ block: "start" });
  }

  let writing = $state(false);
  const box = $derived(`talk:${prId}`);
  /** A comment was begun and left. */
  let begun = $state(false);
  $effect(() => {
    begun = !writing && hasWords(box);
  });
  const send = async (body: string) => (await oncomment?.(body)) ?? null;

  const VERDICT: Record<string, { label: string; tone: string }> = {
    APPROVED: { label: "Approved", tone: "ok" },
    CHANGES_REQUESTED: { label: "Requested changes", tone: "attn" },
    COMMENTED: { label: "Reviewed", tone: "" },
    DISMISSED: { label: "Review dismissed", tone: "" },
  };
  /** A bot's long report is folded: it is seldom what one came to read. */
  const report = (s: Said) => actorFromLogin(s.author_login).kind === "bot" && s.body.length > 600;
</script>

{#if talk.more}<p class="none" data-testid="talk-more">Only the newest comments are kept here. Older ones are on GitHub.</p>{/if}
{#if firstNew && talk.said[0]?.id !== firstNew}
  <p class="news" data-testid="talk-news"><button type="button" class="btn sm" onclick={toFirst}>{news.size} new: go to the first</button></p>
{/if}
{#if talk.said.length}
  <ol data-testid="talk" bind:this={list}>
    {#each talk.said as s (s.id)}
      {@const v = s.review ? (VERDICT[s.review] ?? null) : null}
      <li data-testid="said" data-id={s.id} tabindex="-1">
        <Avatar actor={actorFromLogin(s.author_login)} size={24} />
        <div class="one">
          <div class="top">
            <span class="who">{s.author_login ?? "unknown"}</span>
            {#if news.has(s.id)}<span class="chip new" data-testid="said-new">New</span>{/if}
            {#if v}<span class="chip {v.tone}">{v.label}</span>{/if}
            <time datetime={s.at} title={fullTime(s.at)}>{timeAgo(s.at, now)}</time>
            {#if s.url}{@const url = s.url}<button type="button" title={url} aria-label="Open on GitHub" onclick={() => void open(url)}><Icon name="open" size={13} /></button>{/if}
          </div>
          {#if s.cut}<p class="plain">{s.body}{s.body.length >= 200 ? "…" : ""}</p>
          {:else if report(s)}<details><summary>Show the report</summary><Markdown text={s.body} {open} /></details>
          {:else}<Markdown text={s.body} {open} />{/if}
        </div>
      </li>
    {/each}
  </ol>
{:else}
  <p class="none" data-testid="talk-none">Nobody has commented on the pull request as a whole yet.</p>
{/if}
{#if oncomment}
  <div class="write">
    {#if writing}<ReplyBox thread={box} comment onsend={send} onsent={() => (writing = false)} onclose={() => (writing = false)} />
    {:else}<button type="button" class="btn sm" data-testid="talk-comment" title="On GitHub, at once" onclick={() => (writing = true)}>{begun ? "Go on with your comment" : "Comment"}</button>{/if}
  </div>
{/if}

<style>
  ol { display: flex; flex-direction: column; gap: var(--s-5); margin: 0; padding: 0; list-style: none; }
  li { display: grid; grid-template-columns: 24px minmax(0, 1fr); gap: var(--s-3); }
  .top { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s-2); min-height: 24px; margin-bottom: var(--s-1); }
  .who { font: var(--t-body); font-weight: 600; overflow-wrap: anywhere; }
  .chip { padding: 3px var(--s-1_5); border-radius: var(--r-xs); background: var(--neutral-bg); color: var(--neutral-fg); font: var(--t-label); }
  .chip.new { background: var(--needs-bg); color: var(--needs-fg); }
  .chip.ok { background: var(--ok-bg); color: var(--ok-fg); }
  .chip.attn { background: var(--attn-bg); color: var(--attn-fg); }
  time { color: var(--muted); font: var(--t-mono); }
  li:focus { outline: none; }
  li:focus-visible { outline: 2px solid var(--primary); outline-offset: 4px; border-radius: var(--r-sm); }
  .news { margin: 0 0 var(--s-3); }
  .write { margin-top: var(--s-5); }
  .top button { display: inline-flex; margin-left: auto; padding: var(--s-1); border: 0; border-radius: var(--r-xs); background: none; color: var(--muted); cursor: pointer; }
  .top button:hover { background: var(--hover); color: var(--text); }
  summary { color: var(--text-2); font: var(--t-body); cursor: pointer; }
  details[open] summary { margin-bottom: var(--s-2); }
  .plain { margin: 0; max-width: 76ch; font: var(--t-body); line-height: 1.6; white-space: pre-wrap; overflow-wrap: anywhere; }
  .none { margin: 0 0 var(--s-3); color: var(--muted); font: var(--t-body); }
</style>
