<script lang="ts">
  import type { Snippet } from "svelte";
  import TitleBar from "./TitleBar.svelte";
  import Sidebar from "./Sidebar.svelte";
  import StatusBar from "./StatusBar.svelte";
  import type { Pill } from "../status/pill";
  import type { StatusBarFacts } from "../status/bar";
  import type { GhEntry } from "../status/gh";
  import type { ThemeChoice } from "../theme";

  let {
    pill,
    facts,
    gh,
    user = null,
    theme,
    onTheme,
    view = "inbox",
    onNavigate = () => {},
    children,
  }: {
    pill: Pill;
    facts: StatusBarFacts;
    gh: GhEntry;
    user?: string | null;
    theme: ThemeChoice;
    onTheme: (t: ThemeChoice) => void;
    view?: "inbox" | "status";
    onNavigate?: (v: "inbox" | "status") => void;
    children?: Snippet;
  } = $props();
</script>

<div class="shell">
  <TitleBar {pill} {user} {theme} {onTheme} />
  <div class="body">
    <Sidebar {gh} {view} {onNavigate} />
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
