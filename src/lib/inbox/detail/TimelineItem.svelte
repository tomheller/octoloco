<script lang="ts">
  // One activity timeline entry (U9 part 2, item 117): a mark on the rail (the
  // reviewer's avatar, or an icon for what happened), who did what, and how
  // long ago. Bot entries are compact with a BOT tag, never in a human's
  // colour (DESIGN.md).
  import Icon from "../../shell/Icon.svelte";
  import Avatar from "../../ui/Avatar.svelte";
  import { actorFromLogin } from "../../ui/avatar";
  import { entryMark, fullTime, timeAgo, type TimelineEntry } from "./timeline";

  let { entry, now = Date.now() }: { entry: TimelineEntry; now?: number } = $props();
  const mark = $derived(entryMark(entry.label));
</script>

<li
  class="item"
  class:bot={entry.isBot}
  data-testid="timeline-item"
  data-key={entry.key}
  data-source={entry.source}
>
  <span class="rail" aria-hidden="true">
    {#if entry.source === "review" && entry.actor}
      <Avatar actor={actorFromLogin(entry.actor)} size={24} />
    {:else}
      <span class="mark {mark.tone}"><Icon name={entry.isBot ? "bot" : mark.icon} size={13} /></span>
    {/if}
  </span>
  <span class="text">
    <span class="actor">{entry.actor ?? "someone"}</span>
    {#if entry.isBot}<span class="tag">BOT</span>{/if}
    <span class="what {entry.source === 'review' ? mark.tone : ''}">{entry.label}</span>
  </span>
  <time class="at" datetime={entry.at} title={fullTime(entry.at)}>{timeAgo(entry.at, now)}</time>
</li>

<style>
  .item {
    position: relative;
    display: grid;
    grid-template-columns: 24px minmax(0, 1fr) auto;
    align-items: center;
    gap: var(--s-3);
    padding: var(--s-2) 0;
    font: var(--t-body);
    color: var(--text-2);
  }
  /* The line that joins one mark to the next. */
  .item:not(:last-child)::before {
    content: "";
    position: absolute;
    left: 11.5px;
    top: calc(50% + 14px);
    bottom: calc(-50% + 14px);
    width: 1px;
    background: var(--border);
  }
  .item.bot { padding: var(--s-1) 0; color: var(--muted); }
  .rail { display: flex; justify-content: center; }
  .mark {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 24px;
    height: 24px;
    border-radius: var(--r-pill);
    border: 1px solid var(--border);
    color: var(--muted);
  }
  .mark.ok { color: var(--ok-fg); background: var(--ok-bg); border-color: transparent; }
  .mark.attn { color: var(--attn-fg); background: var(--attn-bg); border-color: transparent; }
  .bot .mark { color: var(--bot-fg); background: var(--bot-bg); border-color: transparent; border-radius: var(--r-sm); }
  .text { min-width: 0; overflow-wrap: anywhere; }
  .actor { font-weight: 600; color: var(--text); margin-right: var(--s-1); }
  .bot .actor { color: var(--bot-fg); }
  .what.ok { color: var(--ok-fg); }
  .what.attn { color: var(--attn-fg); }
  .tag {
    margin-right: var(--s-1);
    padding: 0 var(--s-1);
    border-radius: var(--r-xs);
    background: var(--bot-bg);
    color: var(--bot-fg);
    font: var(--t-chip);
  }
  .at { font: var(--t-mono); font-size: 11.5px; color: var(--muted); white-space: nowrap; }
</style>
