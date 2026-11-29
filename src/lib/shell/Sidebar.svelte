<script lang="ts" module>
  import type { Api } from "../api";
  /** The saved-filter app commands the sidebar calls (U27). */
  export type SavedFilterApi = Pick<Api, "listSavedFilters" | "saveSavedFilter" | "removeSavedFilter">;
</script>

<script lang="ts">
  import Icon from "./Icon.svelte";
  import type { GhEntry } from "../status/gh";
  import type { OrgRow } from "../orgs/picker";
  import type { View } from "./view";
  import type { SavedFilterRow } from "../bindings";

  let {
    gh,
    view = "inbox",
    onNavigate = () => {},
    orgs = [],
    savedApi = null,
    currentQuery = null,
    applySavedFilter = () => {},
  }: {
    gh: GhEntry;
    view?: View;
    onNavigate?: (v: View) => void;
    /** Rows from orgListView(); only enabled ones are listed here. */
    orgs?: OrgRow[];
    /** Saved-filter commands; null hides the Saved filters group. */
    savedApi?: SavedFilterApi | null;
    /** Saved-filter JSON for the active chip set, or null when no chip is active. */
    currentQuery?: ((name: string) => string | null) | null;
    /** Called with a saved filter's stored query when it is clicked. */
    applySavedFilter?: (queryJson: string) => void;
  } = $props();
  const enabled = $derived(orgs.filter((o) => o.enabled).slice(0, 8));

  let saved = $state<SavedFilterRow[]>([]);
  let savedError = $state<string | null>(null);
  let naming = $state(false);
  let draftName = $state("");
  let busy = $state(false);

  const ERROR_TEXT: Record<string, string> = {
    BadName: "Give the filter a name (up to 100 characters).",
    BadQuery: "That filter could not be saved.",
    NotFound: "That filter no longer exists.",
    Database: "Saved filters could not be read or written.",
    Unknown: "Saved filters failed.",
  };

  async function reload(): Promise<void> {
    if (!savedApi) return;
    const r = await savedApi.listSavedFilters();
    if ("ok" in r) saved = r.ok;
    else savedError = ERROR_TEXT[r.error] ?? ERROR_TEXT.Unknown;
  }

  $effect(() => {
    if (savedApi) void reload().catch(() => (savedError = ERROR_TEXT.Unknown));
  });

  async function save(): Promise<void> {
    if (!savedApi || busy) return;
    const name = draftName.trim();
    if (!name) {
      savedError = ERROR_TEXT.BadName;
      return;
    }
    const json = currentQuery?.(name) ?? null;
    if (json === null) {
      savedError = "Add a filter chip before saving.";
      return;
    }
    busy = true;
    try {
      const r = await savedApi.saveSavedFilter(name, json);
      if ("ok" in r) {
        savedError = null;
        naming = false;
        draftName = "";
        await reload();
      } else savedError = ERROR_TEXT[r.error] ?? ERROR_TEXT.Unknown;
    } catch {
      savedError = ERROR_TEXT.Unknown;
    } finally {
      busy = false;
    }
  }

  async function remove(row: SavedFilterRow): Promise<void> {
    if (!savedApi || busy) return;
    busy = true;
    try {
      const r = await savedApi.removeSavedFilter(row.id);
      if ("ok" in r || r.error === "NotFound") savedError = null;
      else savedError = ERROR_TEXT[r.error] ?? ERROR_TEXT.Unknown;
      await reload();
    } catch {
      savedError = ERROR_TEXT.Unknown;
    } finally {
      busy = false;
    }
  }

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
        <div class="saved">
          <button type="button" class="item saved-apply" onclick={() => applySavedFilter(row.query_json)}
            ><Icon name="search" /><span class="saved-name">{row.name}</span></button
          >
          <button
            type="button"
            class="saved-remove"
            aria-label="Delete saved filter {row.name}"
            disabled={busy}
            onclick={() => void remove(row)}>×</button
          >
        </div>
      {:else}
        <span class="empty">No saved filters</span>
      {/each}
      {#if naming}
        <form
          class="saved-form"
          onsubmit={(e) => {
            e.preventDefault();
            void save();
          }}
        >
          <input
            class="saved-input"
            aria-label="Saved filter name"
            maxlength="100"
            placeholder="Filter name"
            bind:value={draftName}
            onkeydown={(e) => {
              if (e.key === "Escape") {
                naming = false;
                draftName = "";
              }
            }}
          />
          <button type="submit" class="saved-save" disabled={busy}>Save</button>
        </form>
      {:else}
        <button
          type="button"
          class="item choose"
          onclick={() => {
            savedError = null;
            naming = true;
          }}>Save current filter…</button
        >
      {/if}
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
    display: flex;
    align-items: center;
  }
  .saved-apply {
    flex: 1 1 auto;
    min-width: 0;
    border: 0;
    background: transparent;
    cursor: pointer;
    text-align: left;
  }
  .saved-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .saved-remove {
    flex: 0 0 auto;
    border: 0;
    background: transparent;
    color: var(--muted);
    cursor: pointer;
    border-radius: var(--r-xs);
    padding: 0 var(--s-1);
    font: var(--t-body);
  }
  .saved-remove:hover {
    background: var(--hover);
    color: var(--text);
  }
  .saved-form {
    display: flex;
    gap: var(--s-1);
    padding: 0 var(--s-1);
  }
  .saved-input {
    flex: 1 1 auto;
    min-width: 0;
    font: var(--t-body);
    padding: var(--s-1) var(--s-2);
    border: 1px solid var(--border-2);
    border-radius: var(--r-md);
    background: var(--surface);
    color: var(--text);
  }
  .saved-save {
    border: 1px solid var(--border-2);
    border-radius: var(--r-md);
    background: var(--surface);
    color: var(--text-2);
    font: var(--t-body);
    cursor: pointer;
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
