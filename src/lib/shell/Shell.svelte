<script lang="ts">
  import type { Snippet } from "svelte";
  import TitleBar from "./TitleBar.svelte";
  import Sidebar from "./Sidebar.svelte";
  import type { Pill } from "../status/pill";
  import type { GhEntry } from "../status/gh";
  import type { ThemeChoice } from "../theme";
  import type { OrgRow } from "../orgs/picker";
  import type { View } from "./view";
  import type { NavCounts, SavedFilterApi } from "./Sidebar.svelte";
  import type { QueryStore } from "../stores/query";

  let {
    pill,
    gh,
    user = null,
    theme,
    onTheme,
    view = "inbox",
    onNavigate = () => {},
    orgs = [],
    orgCounts = {},
    onSelectOrg = () => {},
    savedApi = null,
    query = null,
    applySavedFilter,
    workspaces = [],
    selectedWorkspace = null,
    onSelectWorkspace = () => {},
    counts = null,
    onCommands = () => {},
    onSearch = () => {},
    notice,
    children,
  }: {
    /** A strip under the title bar (the update banner). */
    notice?: Snippet;
    /** Sidebar badges: needs-me (Inbox), pinned, waiting, done, worktrees. */
    counts?: NavCounts | null;
    onCommands?: () => void;
    onSearch?: () => void;
    pill: Pill;
    gh: GhEntry;
    user?: string | null;
    theme: ThemeChoice;
    onTheme: (t: ThemeChoice) => void;
    view?: View;
    onNavigate?: (v: View) => void;
    orgs?: OrgRow[];
    orgCounts?: Record<string, number>;
    onSelectOrg?: (login: string | null) => void;
    savedApi?: SavedFilterApi | null;
    query?: QueryStore | null;
    applySavedFilter?: (queryJson: string) => void;
    workspaces?: string[];
    selectedWorkspace?: string | null;
    onSelectWorkspace?: (name: string | null) => void;
    children?: Snippet;
  } = $props();
</script>

<div class="shell">
  <TitleBar {pill} {user} {theme} {onTheme} {onCommands} {onSearch} />
  {@render notice?.()}
  <div class="body">
    <Sidebar {counts} {gh} {view} {onNavigate} {orgs} {orgCounts} {onSelectOrg} {savedApi} {query} {applySavedFilter} {workspaces} {selectedWorkspace} {onSelectWorkspace} />
    <main class="main" data-testid="main-slot">
      {@render children?.()}
    </main>
  </div>
</div>

<style>
  .shell {
    height: 100vh;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    background: var(--bg);
    color: var(--text);
    font: var(--t-body);
  }
  .body {
    flex: 1 1 auto;
    min-height: 0;
    display: flex;
  }
  .main {
    flex: 1 1 var(--detail-min-w);
    min-width: 0;
    overflow: auto;
    background: var(--bg);
    position: relative;
  }
  /* The inbox view fills the main area by position, and the inbox takes what
     the notices leave by flex: a percentage height of a stretched flex item is
     not definite in every WebView (WebKitGTK), so the inbox used to grow with
     its content and the whole pane scrolled, taking the list's hint bar and the
     session buttons out of view. */
  .main > :global(.inbox-view) {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
  }
  /* Sync-failure notices: at most 40% of the height, scrolling past that. */
  .main :global(.view-notices) {
    flex: 0 1 auto;
    max-height: 40%;
    overflow-y: auto;
  }
  .main :global(.inbox-view > .inbox) {
    flex: 1 1 0;
    min-height: 0;
    height: auto;
  }
</style>
