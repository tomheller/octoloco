<script lang="ts">
  import type { Snippet } from "svelte";
  import TitleBar from "./TitleBar.svelte";
  import Sidebar from "./Sidebar.svelte";
  import StatusBar from "./StatusBar.svelte";
  import type { Pill } from "../status/pill";
  import type { StatusBarFacts } from "../status/bar";
  import type { GhEntry } from "../status/gh";
  import type { ThemeChoice } from "../theme";
  import type { OrgRow } from "../orgs/picker";
  import type { View } from "./view";
  import type { SavedFilterApi } from "./Sidebar.svelte";

  let {
    pill,
    facts,
    gh,
    user = null,
    theme,
    onTheme,
    view = "inbox",
    onNavigate = () => {},
    orgs = [],
    savedApi = null,
    currentQuery = null,
    applySavedFilter = () => {},
    children,
  }: {
    pill: Pill;
    facts: StatusBarFacts;
    gh: GhEntry;
    user?: string | null;
    theme: ThemeChoice;
    onTheme: (t: ThemeChoice) => void;
    view?: View;
    onNavigate?: (v: View) => void;
    orgs?: OrgRow[];
    savedApi?: SavedFilterApi | null;
    currentQuery?: ((name: string) => string | null) | null;
    applySavedFilter?: (queryJson: string) => void;
    children?: Snippet;
  } = $props();
</script>

<div class="shell">
  <TitleBar {pill} {user} {theme} {onTheme} />
  <div class="body">
    <Sidebar {gh} {view} {onNavigate} {orgs} {savedApi} {currentQuery} {applySavedFilter} />
    <main class="main" data-testid="main-slot">
      {@render children?.()}
    </main>
  </div>
  <StatusBar {facts} />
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
  }
</style>
