<script lang="ts" module>
  import type { Api } from "../api";
  /** The saved-filter app commands the sidebar calls (U27). */
  export type SavedFilterApi = Pick<Api, "listSavedFilters" | "saveSavedFilter" | "removeSavedFilter">;
  /** The numbers on the left rail: Inbox is the Needs-me tally. */
  export interface NavCounts {
    inbox: number;
    pinned: number;
    waiting: number;
    done: number;
    worktrees?: number | null;
  }
</script>

<script lang="ts">
  import Icon from "./Icon.svelte";
  import type { SavedFilterRow } from "../bindings";
  import type { GhEntry } from "../status/gh";
  import type { OrgRow } from "../orgs/picker";
  import { isPrList, type View } from "./view";
  import { chips, toQueryText, type QueryStore } from "../stores/query";
  import { cleanName } from "../stores/savedFilters";

  let {
    rail = false,
    counts = null,
    gh,
    view = "inbox",
    onNavigate = () => {},
    orgs = [],
    orgCounts = {},
    onSelectOrg = () => {},
    savedApi = null,
    query = null,
    workspaces = [],
    selectedWorkspace = null,
    onSelectWorkspace = () => {},
    applySavedFilter = (json: string) => {
      query?.loadJSON(json);
    },
  }: {
    /** Icon rail: a PR is open in the split view, so the labels go (DESIGN.md "Inbox anatomy"). */
    rail?: boolean;
    counts?: NavCounts | null;
    gh: GhEntry;
    view?: View;
    onNavigate?: (v: View) => void;
    /** Rows from orgListView(); only enabled ones are listed here. */
    orgs?: OrgRow[];
    /** Needs-me PRs per org, by lower-cased login. */
    orgCounts?: Record<string, number>;
    /** An org was switched on or off as the inbox's org filter; the app shows the inbox. */
    onSelectOrg?: (login: string | null) => void;
    /** Saved-filter commands; null hides the Saved filters group. */
    savedApi?: SavedFilterApi | null;
    /** The active chip set: saved from here, and what a saved filter re-applies to. */
    query?: QueryStore | null;
    /** Re-applies a saved filter's query JSON; defaults to query.loadJSON. */
    applySavedFilter?: (queryJson: string) => void;
    /** Stored workspace names, listed under the Workspaces entry (U31). */
    workspaces?: string[];
    selectedWorkspace?: string | null;
    onSelectWorkspace?: (name: string | null) => void;
  } = $props();
  const enabled = $derived(orgs.filter((o) => o.enabled));

  /** The one org the inbox is narrowed to; null for none or several. */
  let filterOrg = $state<string | null>(null);
  /** U54: an org entry sets the inbox's `org:` filter to that org alone; a second click takes it off. */
  function selectOrg(login: string) {
    if (!query) return;
    const next = isPrList(view) && filterOrg === login.toLowerCase() ? null : login.toLowerCase();
    const text = toQueryText({ ...query.get().filters, org: next ? [next] : [] });
    // The trailing space ends the last word, so it shows as a pill and not as a word being typed.
    query.setText(text === "" ? "" : `${text} `);
    onSelectOrg(next);
  }

  let saved = $state<SavedFilterRow[]>([]);
  let savedError = $state<string | null>(null);
  const LIST_FAILED = "Saved filters could not be read.";
  const SAVE_FAILED = "The filter could not be saved.";
  const DELETE_FAILED = "The filter could not be deleted.";

  let activeChips = $state(0);
  $effect(() => {
    const q = query;
    if (!q) {
      activeChips = 0;
      filterOrg = null;
      return;
    }
    return q.subscribe((s) => {
      activeChips = chips(s.filters).length;
      filterOrg = s.filters.org.length === 1 ? s.filters.org[0] : null;
    });
  });

  let naming = $state(false);
  let newName = $state("");
  let busy = $state(false);

  async function reloadSaved(a: SavedFilterApi): Promise<void> {
    const r = await a.listSavedFilters();
    if ("ok" in r) {
      saved = r.ok;
      savedError = null;
    } else savedError = LIST_FAILED;
  }

  async function saveCurrent(e: SubmitEvent): Promise<void> {
    e.preventDefault();
    const a = savedApi;
    const q = query;
    const name = cleanName(newName);
    if (!a || !q || name === "" || busy) return;
    busy = true;
    try {
      const r = await a.saveSavedFilter(name, q.toJSON(name));
      if ("ok" in r) {
        naming = false;
        newName = "";
        savedError = null;
        await reloadSaved(a);
      } else savedError = SAVE_FAILED;
    } catch {
      savedError = SAVE_FAILED;
    } finally {
      busy = false;
    }
  }

  async function deleteSaved(row: SavedFilterRow): Promise<void> {
    const a = savedApi;
    if (!a) return;
    try {
      const r = await a.removeSavedFilter(row.id);
      if ("ok" in r) {
        saved = saved.filter((s) => s.id !== row.id);
        savedError = null;
      } else savedError = DELETE_FAILED;
    } catch {
      savedError = DELETE_FAILED;
    }
  }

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
    { label: "Repos", icon: "folder", view: "repos" },
    { label: "Worktrees", icon: "worktree", view: "worktrees" },
  ];
  function countFor(label: string): number | null {
    if (!counts) return null;
    switch (label) {
      case "Inbox": return counts.inbox;
      case "Pinned": return counts.pinned;
      case "Waiting": return counts.waiting;
      case "Done": return counts.done;
      case "Worktrees": return counts.worktrees ?? null;
      default: return null;
    }
  }
  const GH_ICON = { ok: "cc", fail: "key", wait: "warn" } as const;
</script>

<nav class="sidebar" class:rail aria-label="Primary">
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
        <Icon name={n.icon} />{n.label}{#if countFor(n.label) !== null}<span class="count" data-testid="nav-count" aria-hidden="true">{countFor(n.label)}</span>{/if}
      </a>
    {/each}
  </div>
  {#if savedApi}
    <div class="group" role="group" aria-label="Saved filters">
      <div class="label">Saved filters</div>
      {#each saved as row (row.id)}
        <div class="saved-row">
          <button type="button" class="item saved" title={row.name} onclick={() => applySavedFilter(row.query_json)}
            ><Icon name="search" /><span class="saved-name">{row.name}</span></button
          >
          <button
            type="button"
            class="saved-delete"
            aria-label="Delete saved filter {row.name}"
            title="Delete"
            onclick={() => deleteSaved(row)}>×</button
          >
        </div>
      {:else}
        {#if !savedError}<span class="empty" title="Search in the inbox, then save the search here to reuse it.">No saved filters</span>{/if}
      {/each}
      {#if savedError}
        <span class="empty" role="alert">{savedError}</span>
      {/if}
      {#if query}
        {#if naming}
          <form class="save-form" aria-label="Save current filter" onsubmit={saveCurrent}>
            <!-- svelte-ignore a11y_autofocus -->
            <input
              class="save-name"
              aria-label="Filter name"
              placeholder="Filter name"
              maxlength="100"
              autofocus
              bind:value={newName}
              onkeydown={(e) => {
                if (e.key === "Escape") {
                  naming = false;
                  newName = "";
                }
              }}
            />
            <button type="submit" class="save-btn" disabled={busy || cleanName(newName) === ""}>Save</button>
          </form>
        {:else}
          <button type="button" class="item choose" disabled={activeChips === 0} onclick={() => (naming = true)}
            ><Icon name="plus" />Save current filter</button
          >
        {/if}
      {/if}
    </div>
  {/if}
  <div class="group orgs">
    <div class="label">Orgs</div>
    {#each enabled as o (o.login.toLowerCase())}
      {@const on = isPrList(view) && filterOrg === o.login.toLowerCase()}
      {@const n = orgCounts[o.login.toLowerCase()] ?? 0}
      <button
        type="button"
        class="item choose org"
        class:current={on}
        data-testid="sidebar-org"
        aria-pressed={on}
        title={on ? `Showing only ${o.label}. Click to show every org.` : `Show only ${o.label}${o.personal ? " (your own repos)" : ""} in the inbox`}
        onclick={() => selectOrg(o.login)}
      ><span class="org-i" aria-hidden="true">{o.label.slice(0, 1).toUpperCase()}</span><span class="ws-name">{o.label}</span>{#if n > 0}<span class="count" aria-label="{n} need you">{n}</span>{/if}</button>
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
    <button
      type="button"
      class="item choose"
      class:current={view === "workspaces"}
      aria-current={view === "workspaces" ? "page" : undefined}
      onclick={() => onNavigate("workspaces")}
    ><Icon name="users" />Workspaces</button>
    {#each workspaces as w (w)}
      <button
        type="button"
        class="item choose"
        data-testid="sidebar-workspace"
        aria-pressed={selectedWorkspace === w}
        class:current={selectedWorkspace === w}
        title={w}
        onclick={() => onSelectWorkspace(selectedWorkspace === w ? null : w)}
      ><span class="ws-name">{w}</span></button>
    {/each}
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
  /* Many saved filters or orgs scroll inside their own group; the main nav and
     the bottom group (Settings, gh status) always stay in view. */
  .group[aria-label="Saved filters"],
  .group.orgs {
    flex: 0 1 auto;
    min-height: 56px;
    overflow-y: auto;
    scrollbar-width: thin;
  }
  .group[aria-label="Saved filters"] > *,
  .group.orgs > * { flex: none; }
  .ws-name { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .sidebar.rail {
    flex-basis: var(--icon-rail-w);
    width: var(--icon-rail-w);
    padding: 14px 6px;
    align-items: center;
  }
  .rail .group[aria-label="Saved filters"],
  .rail .orgs,
  .rail .gh,
  .rail kbd {
    display: none;
  }
  .rail .item {
    width: 40px;
    justify-content: center;
    padding: 0;
    font-size: 0;
    gap: 0;
    position: relative;
  }
  .rail .item .count {
    position: absolute;
    top: 0;
    right: 0;
    margin: 0;
    font-size: 9px;
    padding: 0 3px;
    border-radius: var(--r-pill);
    background: var(--needs-bg);
    color: var(--needs-fg);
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
  .count {
    margin-left: auto;
    font: var(--t-mono);
    font-size: 11px;
    color: var(--muted);
  }
  .current .count {
    color: var(--needs-fg);
    font-weight: 600;
  }
  .org-i {
    flex: none;
    width: 18px;
    height: 18px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border-radius: var(--r-xs);
    background: var(--neutral-bg);
    color: var(--neutral-fg);
    font: var(--t-label);
    font-size: 10px;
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
    flex: 1;
    min-width: 0;
    border: 0;
    background: transparent;
    cursor: pointer;
    text-align: left;
  }
  .saved-row {
    display: flex;
    align-items: center;
    min-width: 0;
  }
  .saved-delete {
    flex: 0 0 auto;
    width: 22px;
    height: 22px;
    border: 0;
    border-radius: var(--r-xs);
    background: transparent;
    color: var(--muted);
    cursor: pointer;
    opacity: 0;
  }
  .saved-row:hover .saved-delete,
  .saved-delete:focus-visible {
    opacity: 1;
  }
  .saved-delete:hover {
    background: var(--hover);
    color: var(--text);
  }
  .choose:disabled {
    cursor: default;
    opacity: 0.5;
  }
  .save-form {
    display: flex;
    gap: var(--s-1);
    padding: 0 4px;
  }
  .save-name {
    flex: 1;
    min-width: 0;
    height: 26px;
    padding: 0 8px;
    border: 1px solid var(--border-2);
    border-radius: var(--r-md);
    background: var(--surface);
    color: var(--text);
    font: var(--t-body);
  }
  .save-btn {
    height: 26px;
    padding: 0 10px;
    border: 1px solid var(--border-2);
    border-radius: var(--r-md);
    background: var(--surface);
    color: var(--text);
    font: var(--t-body);
    cursor: pointer;
  }
  .save-btn:disabled {
    cursor: default;
    opacity: 0.5;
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
