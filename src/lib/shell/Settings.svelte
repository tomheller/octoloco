<script lang="ts">
  // Settings screen (U17/U18): edits every D3 setting plus editor and
  // terminal through the typed settings commands, and shows the stored gh
  // status with rate limits. Values reload from the database on every open.
  import { onMount } from "svelte";
  import type { Api } from "../api";
  import { commands, type ConfiguredCommand, type SettingsView } from "../bindings";
  import { ghPanel, type GhPhase } from "../status/ghPanel";
  import type { GhResultIn } from "../status/pill";
  import Accounts from "./Accounts.svelte";
  import NotifySettings from "./NotifySettings.svelte";
  import { createThemeSettings, THEME_OPTIONS } from "../themeSettings";

  let {
    api,
    gh = null,
    ghPhase = "idle",
    formatTime,
  }: {
    api: Api;
    gh?: GhResultIn | null;
    ghPhase?: GhPhase;
    formatTime?: (ms: number) => string;
  } = $props();

  // U34: theme choices apply to data-theme at once; no restart or Save needed.
  const themeSettings = createThemeSettings();
  let theme = $state(themeSettings.get());
  function chooseTheme(value: string) {
    if (themeSettings.select(value)) theme = themeSettings.get();
  }

  const panel = $derived(ghPanel({ phase: ghPhase, result: gh, formatTime }));
  const fmt = (n: number) => n.toLocaleString("en-US");

  let loaded = $state(false);
  let staleDays = $state("");
  let syncInterval = $state("");
  let worktreeRoot = $state("");
  let mutedBots = $state("");
  let editor = $state("");
  let terminal = $state("");
  // N21: opt-in native notifications; off until the stored value says on.
  let notifications = $state(false);
  let notificationsError = $state(false);
  async function onToggleNotifications(e: Event) {
    const next = (e.currentTarget as HTMLInputElement).checked;
    notifications = next;
    notificationsError = false;
    try {
      const r = await api.setNotificationsEnabled(next);
      if ("error" in r) {
        notifications = !next;
        notificationsError = true;
      }
    } catch {
      notifications = !next;
      notificationsError = true;
    }
  }

  let saving = $state(false);
  let message = $state<{ tone: "ok" | "error"; text: string } | null>(null);
  let testing = $state(false);
  let testStatus = $state<{ tone: "ok" | "error"; text: string; exit?: number } | null>(null);

  const ERRORS: Record<string, string> = {
    InvalidEditor: "The editor command is not valid.",
    InvalidTerminal: "The terminal command is not valid.",
    Database: "Settings could not be stored.",
  };

  // U35: runs the saved command (the backend reads it from the database).
  // Only fixed texts reach the screen; backend text is never shown.
  const TEST_ERRORS: Record<string, string> = {
    Empty: "The command is empty.",
    InvalidCharacters: "The command has invalid characters.",
    SpawnFailed: "The command could not be started.",
    Killed: "The command was stopped.",
    Unreadable: "Settings could not be read.",
  };

  // Control characters in the typed field are refused before any run, with
  // the same typed error the backend gives; the value itself is never shown.
  // eslint-disable-next-line no-control-regex
  const CONTROL = /[\u0000-\u001f\u007f]/;

  async function onTest(which: ConfiguredCommand) {
    if (testing) return;
    testStatus = null;
    if (CONTROL.test(which === "Editor" ? editor : terminal)) {
      testStatus = { tone: "error", text: TEST_ERRORS.InvalidCharacters };
      return;
    }
    testing = true;
    try {
      const status = await commands.testConfiguredCommand(which);
      testStatus =
        status === 0
          ? { tone: "ok", text: "Test passed: the command ran.", exit: status }
          : { tone: "error", text: "Test failed: the command did not run successfully.", exit: status };
    } catch (e) {
      const code = typeof e === "string" ? e : "";
      testStatus = { tone: "error", text: TEST_ERRORS[code] ?? "The test could not run." };
    } finally {
      testing = false;
    }
  }

  function fill(s: SettingsView) {
    staleDays = String(s.stale_days);
    syncInterval = String(s.sync_interval_s);
    worktreeRoot = s.worktree_root;
    mutedBots = s.muted_bots.join("\n");
    editor = s.editor;
    terminal = s.terminal;
  }

  onMount(() => {
    let alive = true;
    api
      .getNotificationsEnabled()
      .then((r) => {
        if (alive && "ok" in r) notifications = r.ok;
      })
      .catch(() => {});
    api
      .getSettings()
      .then((r) => {
        if (!alive) return;
        if ("ok" in r) {
          fill(r.ok);
          loaded = true;
        } else {
          message = { tone: "error", text: ERRORS[r.error] ?? "Settings could not be loaded." };
        }
      })
      .catch(() => {
        if (alive) message = { tone: "error", text: "Settings could not be loaded." };
      });
    return () => {
      alive = false;
    };
  });

  async function onSave(e: Event) {
    e.preventDefault();
    if (saving || !loaded) return;
    saving = true;
    message = null;
    const settings: SettingsView = {
      stale_days: Number(staleDays),
      sync_interval_s: Number(syncInterval),
      worktree_root: worktreeRoot,
      muted_bots: mutedBots
        .split(/[\n,]/)
        .map((b) => b.trim())
        .filter((b) => b !== ""),
      editor,
      terminal,
    };
    try {
      const r = await api.setSettings(settings);
      message =
        "ok" in r
          ? { tone: "ok", text: "Settings saved." }
          : { tone: "error", text: ERRORS[r.error] ?? "Settings could not be saved." };
    } catch {
      message = { tone: "error", text: "Settings could not be saved." };
    } finally {
      saving = false;
    }
  }
</script>

<section class="settings" aria-labelledby="settings-title" data-testid="settings">
  <header class="top">
    <h1 id="settings-title">Settings</h1>
  </header>
  <div class="layout">
  <nav class="snav" aria-label="Settings sections">
    <a href="#settings-appearance">Appearance</a>
    <a href="#settings-notify">Notifications</a>
    <a href="#settings-general">Sync, worktrees &amp; commands</a>
    <a href="#settings-github">GitHub</a>
  </nav>
  <div class="content">
  <div class="card" id="settings-appearance">
  <h2>Appearance</h2>
  <fieldset class="theme" data-testid="settings-theme">
    <legend>Theme</legend>
    {#each THEME_OPTIONS as opt (opt.value)}
      <label class="choice">
        <input type="radio" name="theme" value={opt.value} checked={theme === opt.value} onchange={() => chooseTheme(opt.value)} />
        {opt.label}
      </label>
    {/each}
  </fieldset>

  <div class="notifications" data-testid="settings-notifications">
    <label class="choice">
      <input type="checkbox" checked={notifications} onchange={onToggleNotifications} />
      Notifications
    </label>
    {#if notificationsError}
      <span class="msg error" role="alert">The notifications setting could not be stored.</span>
    {/if}
  </div>

  </div>

  <div class="card" id="settings-notify"><NotifySettings /></div>

  <form class="card" id="settings-general" onsubmit={onSave}>
    <h2>Sync, worktrees &amp; commands</h2>
    <label>Stale days<input type="number" min="0" bind:value={staleDays} disabled={!loaded} /></label>
    <label>Sync interval (seconds)<input type="number" min="0" bind:value={syncInterval} disabled={!loaded} /></label>
    <label>Code root<input type="text" bind:value={worktreeRoot} disabled={!loaded} aria-describedby="root-hint" /></label>
    <p id="root-hint" class="hint" data-testid="root-hint">Clones go to {worktreeRoot || "~/code"}/&lt;org&gt;/&lt;repo&gt;. Worktrees go next to each clone, in &lt;repo&gt;.worktrees/pr-&lt;number&gt;.</p>
    <label>Muted bots (one per line)<textarea rows="3" bind:value={mutedBots} disabled={!loaded}></textarea></label>
    <div class="cmd">
      <label>Editor<input type="text" bind:value={editor} disabled={!loaded} /></label>
      <button type="button" aria-label="Test editor" disabled={!loaded || testing} onclick={() => onTest("Editor")}>Test</button>
    </div>
    <div class="cmd">
      <label>Terminal<input type="text" bind:value={terminal} disabled={!loaded} /></label>
      <button type="button" aria-label="Test terminal" disabled={!loaded || testing} onclick={() => onTest("Terminal")}>Test</button>
    </div>
    {#if testStatus}
      <p class="msg {testStatus.tone}" role={testStatus.tone === "error" ? "alert" : "status"} data-testid="settings-test-status">{testStatus.text}</p>
      {#if testStatus.exit !== undefined}
        <p class="msg {testStatus.tone}" data-testid="settings-test-exit">Exit status {testStatus.exit}</p>
      {/if}
    {/if}
    <div class="actions">
      <button type="submit" disabled={!loaded || saving}>Save</button>
      {#if message}
        <span class="msg {message.tone}" role={message.tone === "error" ? "alert" : "status"} data-testid="settings-message">{message.text}</span>
      {/if}
    </div>
  </form>

  <Accounts {api} />

  <div class="card" id="settings-github">
  <h2>GitHub</h2>
  <div class="gh" data-testid="settings-gh">
    <p class="title">{panel.title}</p>
    <p class="detail">{panel.detail}</p>
    <dl>
      <dt>Authentication</dt>
      <dd data-testid="settings-gh-auth">
        {panel.authenticated === null ? "Unknown" : panel.authenticated ? "Authenticated" : "Not authenticated"}{panel.user ? ` as ${panel.user}` : ""}
      </dd>
    </dl>
    <h3>Rate limits</h3>
    {#if panel.limits.length}
      <table data-testid="settings-rate-limits">
        <thead>
          <tr><th scope="col">Resource</th><th scope="col">Remaining</th><th scope="col">Limit</th><th scope="col">Resets</th></tr>
        </thead>
        <tbody>
          {#each panel.limits as l, i (i)}
            <tr data-resource={l.resource}>
              <th scope="row">{l.resource}</th>
              <td>{fmt(l.remaining)}</td>
              <td>{fmt(l.limit)}</td>
              <td>{l.resets ?? "—"}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    {:else}
      <p class="detail" data-testid="settings-no-rate">No rate-limit information yet.</p>
    {/if}
  </div>
  </div>
  </div>
  </div>
</section>

<style>
  .settings {
    height: 100%;
    overflow: auto;
    font: var(--t-body);
    color: var(--text);
  }
  .top {
    padding: var(--s-5) var(--s-7) var(--s-3);
  }
  h1 { font: var(--t-title); margin: 0; }
  .layout {
    display: grid;
    grid-template-columns: 200px minmax(0, 720px);
    gap: var(--s-7);
    padding: 0 var(--s-7) var(--s-10);
  }
  .snav {
    position: sticky;
    top: 0;
    align-self: start;
    display: flex;
    flex-direction: column;
    gap: var(--s-0_5);
  }
  .snav a {
    padding: var(--s-1_5) var(--s-3);
    border-radius: var(--r-md);
    color: var(--text-2);
    text-decoration: none;
    font-weight: 500;
  }
  .snav a:hover { background: var(--hover); color: var(--text); }
  .content { display: flex; flex-direction: column; gap: var(--s-4); }
  .card {
    padding: var(--s-4) var(--s-5);
    border: 1px solid var(--border);
    border-radius: var(--r-lg);
    background: var(--surface);
  }
  h2 { font: var(--t-heading); margin: 0 0 var(--s-3); }
  h3 { font: var(--t-label); text-transform: uppercase; letter-spacing: 0.06em; margin: var(--s-4) 0 var(--s-2); color: var(--muted); }
  form { display: flex; flex-direction: column; gap: var(--s-3); }
  label {
    display: flex;
    flex-direction: column;
    gap: var(--s-1);
    font-weight: 500;
    color: var(--text);
  }
  input[type="number"], input[type="text"], textarea {
    font: var(--t-body);
    padding: 0 var(--s-2);
    height: 32px;
    border: 1px solid var(--border-2);
    border-radius: var(--r-md);
    background: var(--surface);
    color: var(--text);
  }
  textarea { height: auto; padding: var(--s-2); }
  .theme { display: flex; gap: var(--s-4); margin: 0 0 var(--s-3); padding: var(--s-2) var(--s-3); border: 1px solid var(--border); border-radius: var(--r-md); }
  .notifications { display: flex; align-items: center; gap: var(--s-3); margin: 0; }
  .notifications .choice { flex-direction: row; align-items: center; gap: var(--s-1_5); }
  .theme legend { font: var(--t-chip); font-weight: 500; color: var(--text-2); }
  .theme .choice { flex-direction: row; align-items: center; gap: var(--s-1_5); font-weight: 400; }
  .actions { display: flex; align-items: center; gap: var(--s-3); }
  .cmd { display: flex; align-items: flex-end; gap: var(--s-2); }
  .cmd label { flex: 1; }
  button {
    height: 32px;
    padding: 0 var(--s-4);
    border: 1px solid var(--border-2);
    border-radius: var(--r-md);
    background: var(--surface);
    color: var(--text);
    font: var(--t-body);
    font-weight: 500;
    cursor: pointer;
  }
  button[type="submit"] {
    border-color: var(--primary);
    background: var(--primary);
    color: var(--on-primary);
  }
  button:disabled { opacity: 0.6; cursor: default; }
  .msg.ok { color: var(--ok-fg); }
  .msg.error { color: var(--fail-fg); }
  .detail, .title { margin: 0 0 var(--s-1); }
  .title { font-weight: 600; }
  .detail { color: var(--muted); }
  dl { display: flex; gap: var(--s-2); margin: var(--s-2) 0; }
  dt { color: var(--text-2); }
  dd { margin: 0; }
  table { border-collapse: collapse; width: 100%; font: var(--t-mono); }
  th, td { text-align: left; padding: var(--s-1_5) var(--s-3) var(--s-1_5) 0; border-bottom: 1px solid var(--border); font-weight: 400; }
  thead th { font: var(--t-label); color: var(--muted); text-transform: uppercase; letter-spacing: 0.06em; }
  @media (max-width: 1000px) {
    .layout { grid-template-columns: minmax(0, 1fr); }
    .snav { position: static; flex-direction: row; flex-wrap: wrap; }
  }
</style>
