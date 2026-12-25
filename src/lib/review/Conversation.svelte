<script lang="ts">
  // What people wrote about the PR as a whole (U78): review summaries and
  // general comments, oldest first. Comments on lines are threads.
  import type { Said, Talk } from "../bindings";
  import { fullTime, timeAgo } from "../inbox/detail/timeline";
  import { openExternal, type OpenUrl } from "../opener";
  import Icon from "../shell/Icon.svelte";
  import Avatar from "../ui/Avatar.svelte";
  import { actorFromLogin } from "../ui/avatar";
  import Markdown from "../ui/Markdown.svelte";

  let { talk, now = Date.now(), open = openExternal }: { talk: Talk; now?: number; open?: OpenUrl } = $props();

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
{#if talk.said.length}
  <ol data-testid="talk">
    {#each talk.said as s (s.id)}
      {@const v = s.review ? (VERDICT[s.review] ?? null) : null}
      <li data-testid="said" data-id={s.id}>
        <Avatar actor={actorFromLogin(s.author_login)} size={24} />
        <div class="one">
          <div class="top">
            <span class="who">{s.author_login ?? "unknown"}</span>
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

<style>
  ol { display: flex; flex-direction: column; gap: var(--s-5); margin: 0; padding: 0; list-style: none; }
  li { display: grid; grid-template-columns: 24px minmax(0, 1fr); gap: var(--s-3); }
  .top { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s-2); min-height: 24px; margin-bottom: var(--s-1); }
  .who { font: var(--t-body); font-weight: 600; overflow-wrap: anywhere; }
  .chip { padding: 3px var(--s-1_5); border-radius: var(--r-xs); background: var(--neutral-bg); color: var(--neutral-fg); font: var(--t-label); }
  .chip.ok { background: var(--ok-bg); color: var(--ok-fg); }
  .chip.attn { background: var(--attn-bg); color: var(--attn-fg); }
  time { color: var(--muted); font: var(--t-mono); }
  button { display: inline-flex; margin-left: auto; padding: var(--s-1); border: 0; border-radius: var(--r-xs); background: none; color: var(--muted); cursor: pointer; }
  button:hover { background: var(--hover); color: var(--text); }
  summary { color: var(--text-2); font: var(--t-body); cursor: pointer; }
  details[open] summary { margin-bottom: var(--s-2); }
  .plain { margin: 0; max-width: 76ch; font: var(--t-body); line-height: 1.6; white-space: pre-wrap; overflow-wrap: anywhere; }
  .none { margin: 0 0 var(--s-3); color: var(--muted); font: var(--t-body); }
</style>
