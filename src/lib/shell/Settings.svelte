<script lang="ts">
  import { openOverlay } from "../keyboard/overlayFocus";
  // Settings screen (U17/U18): edits every D3 setting plus editor and
  // terminal through the typed settings commands, and shows the stored gh
  // status with rate limits. Values reload from the database on every open.
  import { onMount } from "svelte";
  import type { Api } from "../api";
  import { commands, type ConfiguredCommand, type SettingsView } from "../bindings";
  import { ghPanel, type GhPhase } from "../status/ghPanel";
  import type { GhResultIn } from "../status/pill";
  import Accounts from "./Accounts.svelte";
  import Select from "../ui/Select.svelte";
  import NotifySettings from "./NotifySettings.svelte";
  import AssistantSettings from "./AssistantSettings.svelte";
  import ClaudeSettings from "./ClaudeSettings.svelte";
  import UpdateSettings from "../updates/UpdateSettings.svelte";
  import type { Updater } from "../updates/updater";
  import { ACCENT_PRESETS, DEFAULT_ACCENT, loadAccent, setAccent } from "../accent";
  import { createThemeSettings, THEME_OPTIONS } from "../themeSettings";

  let {
    api,
    gh = null,
    ghPhase = "idle",
    formatTime,
    updater = null,
    onSaved,
    leaving = false,
    onDirty,
    onStay,
  }: {
    /** The in-app updater; without one the About card is left out. */
    updater?: Updater | null;
    api: Api;
    gh?: GhResultIn | null;
    ghPhase?: GhPhase;
    formatTime?: (ms: number) => string;
    /** Called after a save, so lists that depend on a setting reload. */
    onSaved?: () => void;
    /** True once the user has headed elsewhere while there are unsaved changes. */
    leaving?: boolean;
    /** Unsaved changes appeared or went away; the app keeps this page up while they exist. */
    onDirty?: (dirty: boolean) => void;
    /** The user chose to stay. */
    onStay?: () => void;
  } = $props();

  // U34: theme choices apply to data-theme at once; no restart or Save needed.
  const themeSettings = createThemeSettings();
  let theme = $state(themeSettings.get());
  let accent = $state(loadAccent() ?? DEFAULT_ACCENT);
  const isPreset = $derived(ACCENT_PRESETS.some((p) => p.hex.toUpperCase() === accent.toUpperCase()));
  function chooseAccent(hex: string | null) {
    if (setAccent(hex)) accent = (hex ?? DEFAULT_ACCENT).toUpperCase();
  }
  function chooseTheme(value: string) {
    if (themeSettings.select(value)) theme = themeSettings.get();
  }

  const panel = $derived(ghPanel({ phase: ghPhase, result: gh, formatTime }));
  const fmt = (n: number) => n.toLocaleString("en-US");

  let loaded = $state(false);
  let staleDays = $state("");
  let syncInterval = $state("");
  let sweepInterval = $state("");

  const SYNC_PRESETS: ReadonlyArray<[number, string]> = [
    [30, "Every 30 seconds"], [60, "Every minute"], [120, "Every 2 minutes"], [300, "Every 5 minutes"],
    [600, "Every 10 minutes"], [900, "Every 15 minutes"], [1800, "Every 30 minutes"], [3600, "Every hour"],
  ];
  const SWEEP_PRESETS: ReadonlyArray<[number, string]> = [
    [300, "Every 5 minutes"], [600, "Every 10 minutes"], [1800, "Every 30 minutes"], [3600, "Every hour"], [21600, "Every 6 hours"],
  ];
  /** The presets, plus the stored value when it is none of them (set elsewhere). */
  function choices(presets: ReadonlyArray<[number, string]>, current: string) {
    const list = presets.map(([n, label]) => ({ value: String(n), label }));
    if (current !== "" && !list.some((o) => o.value === current)) list.push({ value: current, label: `Every ${current} seconds` });
    return list.sort((a, b) => Number(a.value) - Number(b.value));
  }
  const syncChoices = $derived(choices(SYNC_PRESETS, syncInterval));
  const sweepChoices = $derived(choices(SWEEP_PRESETS, sweepInterval));
  let worktreeRoot = $state("");
  let mutedBots = $state("");
  let ignoredChecks = $state("");
  let hideDrafts = $state(false);
  let editor = $state("");
  let terminal = $state("");
  // What the database holds: the Test button runs the saved command, so it is
  // only offered while the field matches it.
  let savedEditor = $state("");
  let savedTerminal = $state("");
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

  /** The fields the Save button stores, as typed. */
  const formState = () =>
    JSON.stringify([String(staleDays ?? ""), syncInterval, sweepInterval, worktreeRoot, mutedBots, ignoredChecks, hideDrafts, editor, terminal]);
  let savedState = $state("");
  const dirty = $derived(loaded && formState() !== savedState);
  $effect(() => {
    onDirty?.(dirty);
  });

  let leaveDialog: HTMLElement | undefined = $state();
  $effect(() => {
    if (leaving && leaveDialog) return openOverlay(leaveDialog, () => onStay?.());
  });
  async function saveAndLeave() {
    // A refused save keeps the page up, where its message says why.
    if (!(await save())) onStay?.();
  }

  function fill(s: SettingsView) {
    staleDays = String(s.stale_days);
    syncInterval = String(s.sync_interval_s);
    sweepInterval = String(s.sweep_interval_s);
    worktreeRoot = s.worktree_root;
    mutedBots = s.muted_bots.join("\n");
    ignoredChecks = s.ignored_checks.join("\n");
    hideDrafts = s.hide_drafts;
    editor = s.editor;
    terminal = s.terminal;
    savedEditor = s.editor;
    savedTerminal = s.terminal;
    savedState = formState();
  }

  /** The section in view, for the side nav's highlight. */
  let active = $state("settings-appearance");
  const SECTIONS: ReadonlyArray<[string, string]> = [
    ["settings-appearance", "Appearance"],
    ["settings-notify", "Notifications"],
    ["settings-claude", "Claude Code review"],
    ["settings-assistants", "AI assistants"],
    ["settings-general", "Sync & commands"],
    ["settings-accounts", "GitHub accounts"],
    ["settings-github", "GitHub status"],
    // svelte-ignore state_referenced_locally
    ...(updater ? [["settings-about", "About & updates"] as [string, string]] : []),
  ];

  onMount(() => {
    let alive = true;
    let io: IntersectionObserver | undefined;
    if (typeof IntersectionObserver !== "undefined") {
      io = new IntersectionObserver(
        (entries) => {
          const top = entries.filter((e) => e.isIntersecting).sort((a, b) => a.boundingClientRect.top - b.boundingClientRect.top)[0];
          if (top) active = top.target.id;
        },
        { rootMargin: "0px 0px -70% 0px" },
      );
      for (const [id] of SECTIONS) {
        const el = document.getElementById(id);
        if (el) io.observe(el);
      }
    }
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
      io?.disconnect();
      onDirty?.(false);
    };
  });

  function onSave(e: Event) {
    e.preventDefault();
    void save();
  }

  /** Stores the form; false when nothing was saved. */
  async function save(): Promise<boolean> {
    if (saving || !loaded) return false;
    message = null;
    // An empty or fractional field must not quietly become 0, which turns staleness off.
    if (!/^\d{1,5}$/.test(String(staleDays ?? "").trim())) {
      message = { tone: "error", text: "Stale days must be a whole number, 0 or more." };
      return false;
    }
    saving = true;
    const submitted = formState();
    const settings: SettingsView = {
      stale_days: Number(String(staleDays).trim()),
      sync_interval_s: Number(syncInterval),
      sweep_interval_s: Number(sweepInterval),
      worktree_root: worktreeRoot,
      muted_bots: mutedBots
        .split(/[\n,]/)
        .map((b) => b.trim())
        .filter((b) => b !== ""),
      // Check names may hold commas (matrix jobs), so only lines separate them.
      ignored_checks: ignoredChecks
        .split("\n")
        .map((c) => c.trim())
        .filter((c) => c !== ""),
      hide_drafts: hideDrafts,
      editor,
      terminal,
    };
    try {
      const r = await api.setSettings(settings);
      if ("ok" in r) {
        savedEditor = editor;
        savedTerminal = terminal;
        savedState = submitted;
        onSaved?.();
      }
      message =
        "ok" in r
          ? { tone: "ok", text: "Settings saved." }
          : { tone: "error", text: ERRORS[r.error] ?? "Settings could not be saved." };
      return "ok" in r;
    } catch {
      message = { tone: "error", text: "Settings could not be saved." };
      return false;
    } finally {
      saving = false;
    }
  }
</script>

<section class="settings" aria-labelledby="settings-title" data-testid="settings">
  <header class="top">
    <h1 id="settings-title">Settings</h1>
    <p class="lede">How Octoloco looks, what it tells you, and where it works.</p>
  </header>
  <div class="layout">
    <nav class="snav" aria-label="Settings sections">
      {#each SECTIONS as [id, label] (id)}
        <a href={`#${id}`} class:on={active === id} aria-current={active === id ? "true" : undefined} onclick={() => (active = id)}>{label}</a>
      {/each}
    </nav>
    <div class="content">
      <section class="card" id="settings-appearance" aria-labelledby="h-appearance">
        <div class="card-h"><h2 id="h-appearance">Appearance</h2><p class="sub">Applies at once; nothing to save.</p></div>
        <div class="srow">
          <div class="lab"><span class="name" id="theme-name">Theme</span><p class="help">Follow your system, or force light or dark.</p></div>
          <fieldset class="seg" data-testid="settings-theme" aria-labelledby="theme-name">
            {#each THEME_OPTIONS as opt (opt.value)}
              <label class="opt">
                <input type="radio" name="theme" value={opt.value} checked={theme === opt.value} onchange={() => chooseTheme(opt.value)} />
                <span>{opt.label}</span>
              </label>
            {/each}
          </fieldset>
        </div>
        <div class="srow">
          <div class="lab"><span class="name" id="accent-name">Accent color</span><p class="help">Pick one color; buttons, focus rings and highlights follow it in light and dark. Status colors stay as they are.</p></div>
          <div class="accent" role="radiogroup" aria-labelledby="accent-name" data-testid="settings-accent">
            {#each ACCENT_PRESETS as p (p.hex)}
              <button type="button" role="radio" class="sw" class:on={accent.toUpperCase() === p.hex.toUpperCase()} aria-checked={accent.toUpperCase() === p.hex.toUpperCase()} aria-label={p.name} title={p.name} style:background={p.hex} onclick={() => chooseAccent(p.hex)}></button>
            {/each}
            <label class="sw custom" class:on={!isPreset} title="Custom color" style:background={isPreset ? undefined : accent}>
              <input type="color" aria-label="Custom accent color" value={accent} oninput={(e) => chooseAccent((e.currentTarget as HTMLInputElement).value)} />
              {#if isPreset}<span aria-hidden="true">+</span>{/if}
            </label>
            <button type="button" class="btn" disabled={accent.toUpperCase() === DEFAULT_ACCENT.toUpperCase()} onclick={() => chooseAccent(null)}>Reset</button>
          </div>
        </div>
      </section>

      <section class="card" id="settings-notify" aria-label="Notification settings">
        <div class="card-h"><h2 id="h-notify">Notifications</h2><p class="sub">Each change is stored as you make it.</p></div>
        <div class="srow" data-testid="settings-notifications">
          <div class="lab"><label for="notif-master" class="name">Notifications</label><p class="help">Show a desktop notification when a pull request needs you.</p></div>
          <div class="ctl">
            <input id="notif-master" class="switch" type="checkbox" checked={notifications} onchange={onToggleNotifications} />
          </div>
          {#if notificationsError}
            <span class="msg error wide" role="alert">The notifications setting could not be stored.</span>
          {/if}
        </div>
        <NotifySettings />
      </section>

      <section class="card" id="settings-claude" aria-labelledby="h-claude">
        <div class="card-h"><h2 id="h-claude">Claude Code review</h2><p class="sub">What "Open in Claude" starts a session with. Each change is stored as you make it.</p></div>
        <ClaudeSettings />
      </section>

      <section class="card" id="settings-assistants" aria-labelledby="h-assistants">
        <div class="card-h"><h2 id="h-assistants">AI assistants</h2><p class="sub">Octoloco has no AI of its own. An assistant you already use can connect to it (MCP) and prepare comments for you to check.</p></div>
        <AssistantSettings {api} />
      </section>

      <form class="card" id="settings-general" aria-labelledby="h-general" onsubmit={onSave}>
        <div class="card-h"><h2 id="h-general">Sync &amp; commands</h2><p class="sub">Saved together with the Save button.</p></div>

        <div class="srow">
          <div class="lab"><label for="s-stale" class="name">Stale days</label><p class="help">A pull request with no activity for this long is marked stale. 0 turns it off.</p></div>
          <div class="ctl"><input id="s-stale" class="num" type="number" min="0" bind:value={staleDays} disabled={!loaded} /></div>
        </div>
        <div class="srow">
          <div class="lab"><label for="s-interval" class="name">Sync interval</label><p class="help">How often GitHub is asked for changes while the app is open. Shorter uses more of your rate limit.</p></div>
          <div class="ctl"><Select id="s-interval" label="Sync interval" options={syncChoices} bind:value={syncInterval} disabled={!loaded} /></div>
        </div>
        <div class="srow">
          <div class="lab"><label for="s-sweep" class="name">Closed-PR check</label><p class="help">How often pull requests that vanished from your lists are checked for merged or closed.</p></div>
          <div class="ctl"><Select id="s-sweep" label="Closed-PR check interval" options={sweepChoices} bind:value={sweepInterval} disabled={!loaded} /></div>
        </div>
        <div class="srow stack">
          <div class="lab"><label for="s-root" class="name">Code root</label><p id="root-hint" class="help" data-testid="root-hint">Clones go to {worktreeRoot || "~/code"}/&lt;org&gt;/&lt;repo&gt;. Worktrees go next to each clone, in &lt;repo&gt;.worktrees/pr-&lt;number&gt;.</p></div>
          <div class="ctl wide"><input id="s-root" class="txt mono" type="text" bind:value={worktreeRoot} disabled={!loaded} aria-describedby="root-hint" /></div>
        </div>
        <div class="srow stack">
          <div class="lab"><label for="s-bots" class="name">Muted bots (one per line)</label><p class="help">Activity from these accounts never brings a pull request back.</p></div>
          <div class="ctl wide"><textarea id="s-bots" class="txt mono" rows="3" bind:value={mutedBots} disabled={!loaded}></textarea></div>
        </div>
        <div class="srow">
          <div class="lab"><label for="s-drafts" class="name">Hide draft pull requests</label><p class="help">Drafts, yours included, leave the lists and their counts. Pinned ones stay.</p></div>
          <div class="ctl"><input id="s-drafts" class="switch" type="checkbox" bind:checked={hideDrafts} disabled={!loaded} /></div>
        </div>
        <div class="srow stack">
          <div class="lab"><label for="s-checks" class="name">Checks that don't count as CI failing (one per line)</label><p class="help">For checks that stay red until someone reviews, such as an owners check. Use the job name or "workflow / job"; * matches anything. Applies from the next sync.</p></div>
          <div class="ctl wide"><textarea id="s-checks" class="txt mono" rows="3" bind:value={ignoredChecks} disabled={!loaded}></textarea></div>
        </div>
        <div class="srow stack">
          <div class="lab"><label for="s-editor" class="name">Editor</label><p class="help">Opens a worktree. The path is added as the last argument.</p></div>
          <div class="ctl wide cmd">
            <input id="s-editor" class="txt mono" type="text" bind:value={editor} disabled={!loaded} />
            <button type="button" class="btn" aria-label="Test editor" title={editor !== savedEditor ? "Save to test this command" : undefined} disabled={!loaded || testing || editor !== savedEditor} onclick={() => onTest("Editor")}>Test</button>
          </div>
        </div>
        <div class="srow stack">
          <div class="lab"><label for="s-terminal" class="name">Terminal</label><p class="help">Opens a terminal in a worktree.</p></div>
          <div class="ctl wide cmd">
            <input id="s-terminal" class="txt mono" type="text" bind:value={terminal} disabled={!loaded} />
            <button type="button" class="btn" aria-label="Test terminal" title={terminal !== savedTerminal ? "Save to test this command" : undefined} disabled={!loaded || testing || terminal !== savedTerminal} onclick={() => onTest("Terminal")}>Test</button>
          </div>
        </div>
        {#if testStatus}
          <div class="srow notice">
            <p class="msg {testStatus.tone}" role={testStatus.tone === "error" ? "alert" : "status"} data-testid="settings-test-status">{testStatus.text}</p>
            {#if testStatus.exit !== undefined}
              <p class="msg {testStatus.tone}" data-testid="settings-test-exit">Exit status {testStatus.exit}</p>
            {/if}
          </div>
        {/if}
        <div class="card-f">
          {#if message}
            <span class="msg {message.tone}" role={message.tone === "error" ? "alert" : "status"} data-testid="settings-message">{message.text}</span>
          {/if}
          <button type="submit" class="btn primary" disabled={!loaded || saving}>Save</button>
        </div>
      </form>

      <Accounts {api} />

      <section class="card" id="settings-github" aria-labelledby="h-github">
        <div class="card-h"><h2 id="h-github">GitHub status</h2><p class="sub">The sign-in gh uses, and how much of its quota is left.</p></div>
        <div class="gh" data-testid="settings-gh">
          <div class="srow">
            <div class="lab">
              <span class="name">Sign-in</span>
              <p class="help">{panel.detail}</p>
            </div>
            <div class="ctl">
              <span class="state {panel.state === 'ok' ? 'ok' : 'bad'}" data-testid="settings-gh-auth">
                {panel.authenticated === null ? "Unknown" : panel.authenticated ? "Authenticated" : "Not authenticated"}{panel.user ? ` as ${panel.user}` : ""}
              </span>
            </div>
          </div>
          <div class="rates">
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
                      <td>
                        <span class="meter" aria-hidden="true"><i style:width="{l.limit ? Math.min(100, (l.remaining / l.limit) * 100) : 0}%"></i></span>
                        {fmt(l.remaining)}
                      </td>
                      <td>{fmt(l.limit)}</td>
                      <td>{l.resets ?? "—"}</td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            {:else}
              <p class="help" data-testid="settings-no-rate">No rate-limit information yet.</p>
            {/if}
          </div>
        </div>
      </section>

      {#if updater}
        <section class="card" id="settings-about" aria-labelledby="h-about">
          <div class="card-h"><h2 id="h-about">About &amp; updates</h2><p class="sub">Updates are signed and installed only when you choose.</p></div>
          <UpdateSettings {updater} {formatTime} />
        </section>
      {/if}
    </div>
  </div>
</section>

{#if leaving}
  <div class="scrim" aria-hidden="true"></div>
  <div class="leave" role="alertdialog" aria-modal="true" aria-labelledby="leave-title" aria-describedby="leave-text" tabindex="-1" bind:this={leaveDialog}>
    <h2 id="leave-title">Save your changes?</h2>
    <p id="leave-text">The changes under Sync &amp; commands are not saved yet.</p>
    <div class="leave-actions">
      <button type="button" class="btn" onclick={() => onStay?.()}>Keep editing</button>
      <button type="button" class="btn" onclick={() => onDirty?.(false)}>Discard</button>
      <button type="button" class="btn primary" disabled={saving} onclick={saveAndLeave}>Save</button>
    </div>
  </div>
{/if}

<style>
  .scrim { position: fixed; inset: 0; background: var(--overlay); z-index: 40; }
  .leave { position: fixed; top: 50%; left: 50%; transform: translate(-50%, -50%); z-index: 41; width: min(420px, calc(100vw - 32px)); padding: var(--s-6); background: var(--surface); border: 1px solid var(--border); border-radius: var(--r-lg); box-shadow: var(--shadow-dialog); }
  .leave h2 { margin: 0 0 var(--s-2); font: var(--t-heading); font-size: 16px; }
  .leave p { margin: 0 0 var(--s-5); color: var(--muted); }
  .leave-actions { display: flex; justify-content: flex-end; gap: var(--s-3); }
  .settings { height: 100%; overflow: auto; font: var(--t-body); color: var(--text); }
  .top { padding: var(--s-5) var(--s-7) var(--s-4); }
  h1 { font: var(--t-count); font-size: 44px; line-height: 1.1; letter-spacing: -0.02em; margin: 0; }
  .lede { margin: var(--s-1) 0 0; color: var(--muted); }
  .layout { display: grid; grid-template-columns: 188px minmax(0, 760px); gap: var(--s-7); padding: 0 var(--s-7) var(--s-10); }
  .snav { position: sticky; top: 0; align-self: start; display: flex; flex-direction: column; gap: var(--s-0_5); }
  .snav a {
    padding: var(--s-1_5) var(--s-3);
    border-radius: var(--r-md);
    color: var(--text-2);
    text-decoration: none;
    font-weight: 500;
  }
  .snav a:hover { background: var(--hover); color: var(--text); }
  .snav a.on { color: var(--text); background: var(--surface); box-shadow: 0 0 0 1px var(--border); font-weight: 500; }
  .content { display: flex; flex-direction: column; gap: var(--s-7); min-width: 0; }

  /* Shared by this screen's cards, including Accounts and NotifySettings. */
  .settings :global(.card) { background: transparent; }
  .settings :global(.card-h) { padding: 0 0 var(--s-2); }
  .settings :global(.card-h h2) { font: var(--t-heading); font-size: 16px; margin: 0; }
  .settings :global(.card-h .sub) { margin: var(--s-0_5) 0 0; color: var(--muted); font-size: 12.5px; }
  .settings :global(.card-f) { display: flex; align-items: center; justify-content: flex-end; gap: var(--s-3); padding: var(--s-3) 0; border-top: 1px solid var(--border); }
  .settings :global(.srow) {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    gap: var(--s-2) var(--s-5);
    padding: var(--s-4) 0;
    border-top: 1px solid var(--border);
  }
  .settings :global(.srow.stack) { grid-template-columns: minmax(0, 1fr); align-items: start; }
  .settings :global(.srow .wide) { grid-column: 1 / -1; }
  .settings :global(.lab) { min-width: 0; }
  .settings :global(.name) { display: block; font-weight: 500; color: var(--text); }
  .settings :global(.help) { margin: 2px 0 0; color: var(--muted); font-size: 12.5px; line-height: 1.45; overflow-wrap: anywhere; }
  .settings :global(.ctl) { display: flex; align-items: center; gap: var(--s-2); }
  .settings :global(.ctl.wide) { width: 100%; }
  .settings :global(.cmd .txt) { flex: 1; }

  .settings :global(input.txt), .settings :global(input.num), .settings :global(textarea.txt), .settings :global(select), .settings :global(input[type="time"]) {
    font: var(--t-body);
    height: 32px;
    padding: 0 var(--s-2);
    border: 1px solid var(--border-2);
    border-radius: var(--r-md);
    background: var(--surface);
    color: var(--text);
    box-sizing: border-box;
  }
  .settings :global(input.txt) { width: 100%; }
  .settings :global(input.num) { width: 96px; text-align: right; }
  .settings :global(textarea.txt) { width: 100%; height: auto; padding: var(--s-2); resize: vertical; }
  .settings :global(.mono) { font: var(--t-mono); }
  .settings :global(input:focus-visible), .settings :global(textarea:focus-visible), .settings :global(select:focus-visible), .settings :global(button:focus-visible) {
    outline: 2px solid var(--needs);
    outline-offset: 1px;
  }

  .settings :global(.btn) {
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
  .settings :global(.btn:hover:not(:disabled)) { background: var(--hover); }
  .settings :global(.btn.primary) { border-color: var(--primary); background: var(--primary); color: var(--on-primary); }
  .settings :global(.btn.primary:hover:not(:disabled)) { background: var(--primary); filter: brightness(1.08); }
  .settings :global(.btn:disabled) { opacity: 0.6; cursor: default; }

  /* A segmented control: the radios stay real, only the look changes. */
  .seg { display: inline-flex; margin: 0; padding: 2px; gap: 2px; border: 0; border-radius: var(--r-md); background: var(--neutral-bg); }
  .seg .opt { position: relative; display: block; }
  .seg input { position: absolute; inset: 0; opacity: 0; margin: 0; cursor: pointer; }
  .seg span { display: block; padding: 5px 12px; border-radius: var(--r-sm); color: var(--text-2); font-weight: 500; white-space: nowrap; }
  .seg .opt:has(input:checked) span { background: var(--surface); color: var(--text); box-shadow: 0 0 0 1px var(--border-2); }
  .seg .opt:has(input:focus-visible) span { outline: 2px solid var(--needs); }

  .msg.ok { color: var(--ok-fg); margin: 0; }
  .msg.error { color: var(--fail-fg); margin: 0; }
  .notice { display: flex; gap: var(--s-4); }

  .state { padding: 2px 10px; border-radius: var(--r-pill); font: var(--t-chip); font-weight: 600; white-space: nowrap; }
  .state.ok { background: var(--ok-bg); color: var(--ok-fg); }
  .state.bad { background: var(--fail-bg); color: var(--fail-fg); }
  .rates { padding: var(--s-2) 0 var(--s-4); }
  h3 { font: var(--t-label); text-transform: uppercase; letter-spacing: 0.06em; margin: var(--s-2) 0 var(--s-2); color: var(--muted); }
  table { border-collapse: collapse; width: 100%; font: var(--t-mono); }
  th, td { text-align: left; padding: var(--s-1_5) var(--s-3) var(--s-1_5) 0; border-bottom: 1px solid var(--border); font-weight: 400; }
  tbody tr:last-child th, tbody tr:last-child td { border-bottom: 0; }
  thead th { font: var(--t-label); color: var(--muted); text-transform: uppercase; letter-spacing: 0.06em; }
  .meter { display: inline-block; width: 56px; height: 6px; margin-right: var(--s-2); border-radius: var(--r-pill); background: var(--neutral-bg); vertical-align: middle; overflow: hidden; }
  .meter i { display: block; height: 100%; background: var(--ok-fg); }

  @media (max-width: 1000px) {
    .layout { grid-template-columns: minmax(0, 1fr); padding: 0 var(--s-5) var(--s-10); }
    .top { padding-inline: var(--s-5); }
    .snav { position: static; flex-direction: row; flex-wrap: wrap; }
  }
  .accent { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s-2); }
  .sw { position: relative; width: 26px; height: 26px; padding: 0; border-radius: var(--r-pill); border: 2px solid var(--surface); box-shadow: 0 0 0 1px var(--border-2); cursor: pointer; display: inline-flex; align-items: center; justify-content: center; color: var(--muted); font: var(--t-chip); overflow: hidden; }
  .sw.on { box-shadow: 0 0 0 2px var(--text); }
  .sw:has(input:focus-visible), .sw:focus-visible { outline: 2px solid var(--needs); outline-offset: 2px; }
  .sw.custom { background: var(--surface); }
  .sw.custom input { position: absolute; inset: 0; opacity: 0; width: 100%; height: 100%; cursor: pointer; }
</style>
