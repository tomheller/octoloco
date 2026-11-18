<script lang="ts">
  // Wires the shell to the backend through the Api wrapper. Everything it
  // shows is derived by the pure functions in lib/status; this file only
  // collects inputs.
  import { onMount } from "svelte";
  import Shell from "./lib/shell/Shell.svelte";
  import StatusScreen from "./lib/status/StatusScreen.svelte";
  import { tauriApi, type Api } from "./lib/api";
  import { statusPill, type GhResultIn, type ScopeRowIn, type SyncEventIn } from "./lib/status/pill";
  import { statusBar } from "./lib/status/bar";
  import { ghEntry } from "./lib/status/gh";
  import type { GhPhase } from "./lib/status/ghPanel";
  import { DEFAULT_STALE_MS, initialSyncRun, syncRunReducer, type SyncRunAction } from "./lib/status/syncRun";
  import { applyTheme, loadTheme, setTheme, type ThemeChoice } from "./lib/theme";

  let {
    api = tauriApi,
    formatTime,
    clock = () => Date.now(),
    staleMs = DEFAULT_STALE_MS,
    tickMs = 30_000,
  }: {
    api?: Api;
    formatTime?: (ms: number) => string;
    /** Injected clock for the sync-run staleness timeout. */
    clock?: () => number;
    staleMs?: number;
    tickMs?: number;
  } = $props();

  const MAX_EVENTS = 20;

  let gh = $state<GhResultIn | null>(null);
  let scopes = $state<ScopeRowIn[]>([]);
  let events = $state<SyncEventIn[]>([]);
  let online = $state(typeof navigator === "undefined" ? true : navigator.onLine !== false);
  let now = $state(Date.now());
  let theme = $state<ThemeChoice>(loadTheme());
  let ghPhase = $state<GhPhase>("idle");
  let run = $state(initialSyncRun);
  let view = $state<"inbox" | "status">("inbox");

  const input = $derived({ gh, scopes, events, online, now, formatTime });
  const pill = $derived(statusPill(input));
  const facts = $derived(statusBar(input));
  const ghStatus = $derived(ghEntry(gh));
  const user = $derived(
    gh && "ok" in gh && typeof gh.ok.user === "string" ? gh.ok.user : null,
  );

  function dispatch(a: SyncRunAction) {
    run = syncRunReducer(run, a);
  }

  function push(e: SyncEventIn) {
    events = [...events, e].slice(-MAX_EVENTS);
    now = Date.now();
    dispatch({ type: e.type, payload: e.payload, at: clock() });
  }

  // Each call settles on its own, so one failing never hides the other.
  // A thrown error becomes a typed "Unknown"; its text is dropped.
  async function loadStatus() {
    if (ghPhase === "loading") return;
    ghPhase = "loading";
    const [g, s] = await Promise.allSettled([api.checkGh(), api.syncStatus()]);
    gh = g.status === "fulfilled" ? (g.value as GhResultIn) : { error: "Unknown" };
    if (s.status === "fulfilled" && "ok" in s.value && Array.isArray(s.value.ok)) scopes = s.value.ok;
    ghPhase = "done";
    now = Date.now();
  }

  function onTheme(t: ThemeChoice) {
    theme = t;
    setTheme(t);
  }

  onMount(() => {
    applyTheme(theme);
    const unlisten: Array<() => void> = [];
    let alive = true;
    const keep = (p: Promise<() => void>) =>
      p.then((u) => (alive ? unlisten.push(u) : u())).catch(() => {});
    keep(api.onSyncProgress((p) => push({ type: "progress", payload: p })));
    keep(
      api.onSyncDone((d) => {
        push({ type: "done", payload: d });
        loadStatus().catch(() => {});
      }),
    );
    loadStatus().catch(() => {});

    const setOnline = () => (online = true);
    const setOffline = () => (online = false);
    window.addEventListener("online", setOnline);
    window.addEventListener("offline", setOffline);
    const tick = setInterval(() => {
      now = Date.now();
      dispatch({ type: "tick", at: clock(), staleMs });
    }, tickMs);

    return () => {
      alive = false;
      unlisten.forEach((u) => u());
      window.removeEventListener("online", setOnline);
      window.removeEventListener("offline", setOffline);
      clearInterval(tick);
    };
  });
</script>

<Shell {pill} {facts} gh={ghStatus} {user} {theme} {onTheme} {view} onNavigate={(v) => (view = v)}>
  {#if view === "status"}
    <StatusScreen {api} {gh} {ghPhase} {run} {formatTime} onRecheck={() => loadStatus().catch(() => {})} />
  {:else}
    <section class="placeholder" aria-label="Inbox">
      <h1>Inbox</h1>
      <p>Pull requests will appear here.</p>
    </section>
  {/if}
</Shell>

<style>
  .placeholder {
    padding: 22px var(--s-7);
  }
  h1 {
    margin: 0 0 var(--s-1);
    font: var(--t-title);
    color: var(--text);
  }
  p {
    margin: 0;
    color: var(--muted);
  }
</style>
