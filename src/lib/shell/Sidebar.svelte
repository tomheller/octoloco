<script lang="ts" module>
  import type { Api } from "../api";
  /** The saved-filter app command the sidebar calls (U27). */
  export type SavedFilterApi = Pick<Api, "listSavedFilters">;
</script>

<script lang="ts">
  import Icon from "./Icon.svelte";
  import type { SavedFilterRow } from "../bindings";
  import type { GhEntry } from "../status/gh";
  import type { OrgRow } from "../orgs/picker";
  import type { View } from "./view";

  let {
    gh,
    view = "inbox",
    onNavigate = () => {},
    orgs = [],
    savedApi = null,
  }: {
    gh: GhEntry;
    view?: View;
    onNavigate?: (v: View) => void;
    /** Rows from orgListView(); only enabled ones are listed here. */
    orgs?: OrgRow[];
    /** Saved-filter commands; null hides the Saved filters group. */
    savedApi?: SavedFilterApi | null;
  } = $props();
  const enabled = $derived(orgs.filter((o) => o.enabled).slice(0, 8));

  let saved = $state<SavedFilterRow[]>([]);
  let savedError = $state<string | null>(null);
  const LIST_FAILED = "Saved filters could not be read.";

  $effect(() => {
    const a = savedApi;
    if (!a) return;
    a.listSavedFilters()
      .then((r) => {
        if ("ok" in r) {
          saved = r.ok;
          savedError = null;
        } else savedError = LIST_FAILED;
      })
      .catch(() => (savedError = LIST_FAILED));
  });

  const NAV: { label: string; icon: string; view: View | null }[] = [
    { label: "Inbox", icon: "inbox", view: "inbox" },
    { label: "Pinned", icon: "pin", view: "Pinned" },
    // Snoozed is a disposition rather than an inbox bucket; the current
    // typed API cannot list it, so keep this design entry inert for now.
    { label: "Snoozed", icon: "snooze", view: null },
    { label: "Waiting", icon: "pend", view: "Waiting" },
    { label: "Done", icon: "check", view: "Done" },
  ];
  const GH_ICON = { ok: "cc", fail: "key", wait: "warn" } as const;
</script>

<nav class="sidebar" aria-label="Primary">
  <div class="group">
    {#each NAV as n (n.label)}
      {@const current = n.view !== null && n.view === view}
      <a
        href="#/"
        class="item"
        class:current
        aria-current={current ? "page" : undefined}
        onclick={(e) => {
          if (n.view !== null) {
            e.preventDefault();
            onNavigate(n.view);
          }
        }}
      >
        <Icon name={n.icon} />{n.label}
      </a>
    {/each}
  </div>
  {#if savedApi}
    <div class="group" role="group" aria-label="Saved filters">
      <div class="label">Saved filters</div>
      {#each saved as row (row.id)}
        <span class="item saved" title={row.name}><Icon name="search" /><span class="saved-name">{row.name}</span></span>
      {:else}
        <span class="empty">{savedError ? "" : "No saved filters"}</span>
      {/each}
      {#if savedError}
        <span class="empty" role="alert">{savedError}</span>
      {/if}
    </div>
  {/if}
  <div class="group">
    <div class="label">Orgs</div>
    {#each enabled as o (o.login.toLowerCase())}
      <span class="org">{o.label}</span>
    {:else}
      <span class="empty">No orgs enabled</span>
    {/each}
    <button
      type="button"
      class="item choose"
      class:current={view === "orgs"}
      aria-current={view === "orgs" ? "page" : undefined}
      onclick={() => onNavigate("orgs")}
    ><Icon name="users" />Choose orgs…</button>
  </div>
  <div class="group bottom">
    <a
      href="#/"
      class="item"
      class:current={view === "settings"}
      aria-current={view === "settings" ? "page" : undefined}
      onclick={(e) => {
        e.preventDefault();
        onNavigate("settings");
      }}
    ><Icon name="gear" />Settings<kbd>⌘,</kbd></a>
    <button
      type="button"
      class="gh tone-{gh.tone}"
      class:current={view === "status"}
      data-testid="gh-status"
      aria-label="Open sync and gh status"
      aria-current={view === "status" ? "page" : undefined}
      onclick={() => onNavigate("status")}
    ><span class="glyph"><Icon name={GH_ICON[gh.tone]} size={13} /></span>{gh.label}</button>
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
  .org {
    padding: var(--s-1) 10px;
    font: var(--t-body);
    color: var(--text-2);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .choose {
    border: 0;
    background: transparent;
    cursor: pointer;
    text-align: left;
  }
  .choose.current {
    background: var(--hover);
  }
  .empty {
    padding: 0 10px;
    font: var(--t-body);
    font-size: 12px;
    color: var(--muted);
  }
  .saved {
    min-width: 0;
  }
  .saved-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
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
    border: 0;
    background: transparent;
    border-radius: var(--r-md);
    cursor: pointer;
    text-align: left;
    display: flex;
    align-items: center;
    gap: var(--s-2);
    padding: var(--s-2) 10px var(--s-1);
    font: var(--t-body);
    font-size: 11.5px;
    color: var(--muted);
  }
  .gh:hover,
  .gh.current {
    background: var(--hover);
    color: var(--text-2);
  }
  .glyph {
    display: inline-flex;
  }
  .tone-ok .glyph { color: var(--ok-fg); }
  .tone-fail .glyph { color: var(--fail-fg); }
  .tone-wait .glyph { color: var(--wait-fg); }
</style>
