<script lang="ts">
  import Icon from "./Icon.svelte";
  import type { GhEntry } from "../status/gh";

  let { gh }: { gh: GhEntry } = $props();

  // Static entries from DESIGN.md "Inbox anatomy"; not wired yet.
  const NAV = [
    { label: "Inbox", icon: "inbox" },
    { label: "Pinned", icon: "pin" },
    { label: "Snoozed", icon: "snooze" },
    { label: "Waiting", icon: "pend" },
    { label: "Done", icon: "check" },
  ];
  const GH_ICON = { ok: "cc", fail: "key", wait: "warn" } as const;
</script>

<nav class="sidebar" aria-label="Primary">
  <div class="group">
    {#each NAV as n, i (n.label)}
      <a href="#/" class="item" class:current={i === 0} aria-current={i === 0 ? "page" : undefined}>
        <Icon name={n.icon} />{n.label}
      </a>
    {/each}
  </div>
  <div class="group">
    <div class="label">Orgs</div>
    <span class="empty">No orgs yet</span>
  </div>
  <div class="group bottom">
    <a href="#/" class="item"><Icon name="gear" />Settings<kbd>⌘,</kbd></a>
    <div class="gh tone-{gh.tone}" data-testid="gh-status">
      <span class="glyph"><Icon name={GH_ICON[gh.tone]} size={13} /></span>{gh.label}
    </div>
  </div>
</nav>

<style>
  .sidebar {
    flex: 0 0 var(--sidebar-w);
    width: var(--sidebar-w);
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    gap: 18px;
    padding: 14px 10px;
    background: var(--rail);
    border-right: 1px solid var(--border);
    overflow: hidden;
  }
  .group {
    display: flex;
    flex-direction: column;
    gap: var(--s-0_5);
  }
  .bottom {
    margin-top: auto;
  }
  .item {
    display: flex;
    align-items: center;
    gap: 10px;
    height: 30px;
    padding: 0 10px;
    border-radius: var(--r-md);
    color: var(--text-2);
    text-decoration: none;
    font: var(--t-body);
  }
  .item:hover {
    background: var(--hover);
  }
  .item.current {
    background: var(--surface);
    box-shadow: 0 0 0 1px var(--border);
    color: var(--text);
    font-weight: 600;
  }
  .label {
    padding: 0 10px var(--s-1);
    font: var(--t-label);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--muted);
  }
  .empty {
    padding: 0 10px;
    font: var(--t-body);
    font-size: 12px;
    color: var(--muted);
  }
  kbd {
    margin-left: auto;
    font: var(--t-mono);
    font-size: 10.5px;
    padding: 1px 5px;
    border-radius: var(--r-xs);
    border: 1px solid var(--border-2);
    background: var(--kbd);
    color: var(--text-2);
  }
  .gh {
    display: flex;
    align-items: center;
    gap: var(--s-2);
    padding: var(--s-2) 10px 0;
    font: var(--t-body);
    font-size: 11.5px;
    color: var(--muted);
  }
  .glyph {
    display: inline-flex;
  }
  .tone-ok .glyph { color: var(--ok-fg); }
  .tone-fail .glyph { color: var(--fail-fg); }
  .tone-wait .glyph { color: var(--wait-fg); }
</style>
