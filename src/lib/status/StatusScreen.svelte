<script lang="ts">
  // Sync & gh status screen (U17/S9/U19). Display only: the view models come
  // from ghPanel(), refreshMessage() and syncRunView(); this file renders them
  // and guards the Refresh button against double clicks.
  import Icon from "../shell/Icon.svelte";
  import type { Api } from "../api";
  import { ghPanel, type GhPhase } from "./ghPanel";
  import type { GhResultIn } from "./pill";
  import { refreshMessage, type RefreshMessage } from "./refresh";
  import { syncRunView, type SyncRunState } from "./syncRun";

  let {
    api,
    gh,
    ghPhase,
    run,
    formatTime,
    onRecheck = () => {},
    canSync = null,
    onPickOrgs = () => {},
  }: {
    api: Api;
    gh: GhResultIn | null;
    ghPhase: GhPhase;
    run: SyncRunState;
    formatTime?: (ms: number) => string;
    onRecheck?: () => void;
    /** From the stored org list: false when no org is enabled, null if unknown. */
    canSync?: boolean | null;
    onPickOrgs?: () => void;
  } = $props();
  const blocked = $derived(canSync === false);

  const panel = $derived(ghPanel({ phase: ghPhase, result: gh, formatTime }));
  const runView = $derived(syncRunView(run, formatTime));
  const fmt = (n: number) => n.toLocaleString("en-US");

  const PANEL_ICON: Record<string, string> = {
    ok: "cc",
    "missing-scope": "warn",
    unauthenticated: "key",
    missing: "key",
    failed: "warn",
    loading: "sync",
    "no-data": "pend",
  };
  const PANEL_TONE: Record<string, string> = {
    ok: "ok",
    "missing-scope": "attn",
    unauthenticated: "fail",
    missing: "fail",
    failed: "attn",
    loading: "needs",
    "no-data": "neutral",
  };

  let refreshing = $state(false);
  let message = $state<RefreshMessage | null>(null);

  async function onRefresh() {
    if (refreshing || blocked) return; // double-click safe even before the DOM disables it
    refreshing = true;
    try {
      message = refreshMessage(await api.refresh());
    } catch {
      message = refreshMessage(null);
    } finally {
      refreshing = false;
    }
  }
</script>

<div class="screen">
  <h1>Sync &amp; gh status</h1>

  <section class="card" aria-labelledby="gh-h">
    <h2 id="gh-h">GitHub CLI</h2>
    <div class="banner tone-{PANEL_TONE[panel.state]}" data-testid="gh-panel" data-state={panel.state}>
      <span class="glyph"><Icon name={PANEL_ICON[panel.state]} size={17} /></span>
      <span class="text">
        <b data-testid="gh-title">{panel.title}</b>
        <span data-testid="gh-detail">{panel.detail}</span>
        {#if panel.failure}<span class="code" data-testid="gh-failure">code: {panel.failure}</span>{/if}
      </span>
      <button type="button" onclick={onRecheck} disabled={ghPhase === "loading"}>Re-check</button>
    </div>

    {#if panel.installed !== null}
      <dl class="facts">
        <dt>Installed</dt><dd data-testid="gh-installed">{panel.installed ? "yes" : "no"}</dd>
        <dt>Authenticated</dt><dd data-testid="gh-authenticated">{panel.authenticated ? "yes" : "no"}</dd>
        <dt>User</dt><dd data-testid="gh-user">{panel.user ?? "—"}</dd>
        <dt>Scopes</dt>
        <dd data-testid="gh-scopes">
          {#if panel.scopes.length === 0}none{/if}
          {#each panel.scopes as s (s)}<code>{s}</code>{/each}
          {#each panel.missingScopes as s (s)}<code class="missing" title="required scope missing">{s} missing</code>{/each}
        </dd>
      </dl>

      {#if panel.limits.length}
        <table class="limits" data-testid="rate-limits">
          <thead>
            <tr><th scope="col">Resource</th><th scope="col">Used</th><th scope="col">Limit</th><th scope="col">Remaining</th><th scope="col">Resets</th></tr>
          </thead>
          <tbody>
            {#each panel.limits as l, i (i)}
              <tr class:exhausted={l.exhausted} data-resource={l.resource}>
                <th scope="row">
                  <span class="meter" role="meter" aria-valuenow={l.remaining} aria-valuemin={0} aria-valuemax={l.limit} aria-label="{l.resource} remaining">
                    <span style:width="{(l.remaining / l.limit) * 100}%"></span>
                  </span>{l.resource}
                </th>
                <td>{fmt(l.used)}</td>
                <td>{fmt(l.limit)}</td>
                <td>{fmt(l.remaining)}</td>
                <td>{l.resets ?? "—"}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      {/if}
    {/if}
  </section>

  <section class="card" aria-labelledby="sync-h">
    <h2 id="sync-h">Sync</h2>
    <div class="row">
      <span class="headline tone-{runView.tone}" role="status" data-testid="sync-run">{runView.headline}</span>
      <button type="button" class="primary" onclick={onRefresh} disabled={refreshing || blocked} aria-busy={refreshing} aria-describedby={blocked ? "pick-hint" : undefined}>
        <Icon name="sync" size={14} />{refreshing ? "Refreshing…" : "Refresh"}
      </button>
    </div>
    {#if runView.detail}
      <p class="msg" data-testid="sync-detail">{runView.detail}</p>
    {/if}
    {#if runView.sweep}
      <p class="msg" data-testid="sync-sweep">{runView.sweep}</p>
    {/if}
    {#if blocked}
      <p class="msg tone-wait" id="pick-hint" data-testid="pick-hint">
        No org is enabled, so there is nothing to sync.
        <button type="button" class="link" onclick={onPickOrgs}>Pick orgs</button>
      </p>
    {/if}
    {#if message}
      {#if message.isError}
        <p class="msg tone-fail" role="alert" data-testid="refresh-msg" data-outcome={message.outcome}>{message.text}</p>
      {:else}
        <p class="msg tone-{message.tone}" role="status" data-testid="refresh-msg" data-outcome={message.outcome}>{message.text}</p>
      {/if}
    {/if}
    {#if runView.rows.length}
      <ul class="orgs" data-testid="org-results">
        {#each runView.rows as o, i (i)}
          <li data-ok={o.ok}>
            <span class="glyph tone-{o.ok ? 'ok' : 'fail'}"><Icon name={o.ok ? "cc" : "warn"} size={13} /></span>
            <span class="org">{o.org}</span>
            <span class="meta">{o.ok ? `${fmt(o.prs)} PRs` : o.error}</span>
          </li>
        {/each}
      </ul>
    {/if}
  </section>
</div>

<style>
  .screen {
    max-width: 760px;
    padding: 22px var(--s-7);
    display: flex;
    flex-direction: column;
    gap: var(--s-5);
  }
  h1 {
    margin: 0;
    font: var(--t-count); font-size: 44px; line-height: 1.1; letter-spacing: -0.02em;
    color: var(--text);
  }
  h2 {
    margin: 0 0 var(--s-3);
    font: var(--t-heading);
    color: var(--text);
  }
  .card {
    padding: var(--s-4);
    border-radius: var(--r-lg);
    border: 1px solid var(--border);
    background: var(--surface);
  }
  .banner {
    display: flex;
    align-items: center;
    gap: var(--s-3);
    padding: 10px 14px;
    border-radius: var(--r-lg);
  }
  .text {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: var(--s-0_5);
    color: var(--text-2);
    font-size: 12px;
  }
  .text b {
    color: var(--text);
    font-weight: 600;
    font-size: 13px;
  }
  .code {
    font: var(--t-mono);
  }
  .glyph {
    display: inline-flex;
  }
  .tone-ok { background: var(--ok-bg); color: var(--ok-fg); }
  .tone-attn { background: var(--attn-bg); color: var(--attn-fg); }
  .tone-fail { background: var(--fail-bg); color: var(--fail-fg); }
  .tone-needs { background: var(--needs-bg); color: var(--needs-fg); }
  .tone-wait { background: var(--wait-bg); color: var(--wait-fg); }
  .tone-neutral { background: var(--neutral-bg); color: var(--neutral-fg); }
  button {
    height: 30px;
    display: inline-flex;
    align-items: center;
    gap: var(--s-1_5);
    padding: 0 var(--s-3);
    border-radius: var(--r-md);
    border: 1px solid var(--border-2);
    background: var(--surface);
    color: var(--text);
    font: var(--t-body);
    font-weight: 500;
    cursor: pointer;
  }
  button.link {
    height: auto;
    padding: 0;
    border: 0;
    background: transparent;
    color: inherit;
    text-decoration: underline;
    display: inline;
  }
  button.primary {
    border: 0;
    background: var(--primary);
    color: var(--on-primary);
    font-weight: 600;
  }
  button:disabled {
    opacity: 0.6;
    cursor: default;
  }
  .facts {
    display: grid;
    grid-template-columns: 120px 1fr;
    gap: var(--s-1_5) var(--s-3);
    margin: var(--s-4) 0 0;
    color: var(--text-2);
  }
  dt {
    color: var(--muted);
  }
  dd {
    margin: 0;
    display: flex;
    flex-wrap: wrap;
    gap: var(--s-1_5);
  }
  code {
    font: var(--t-mono);
    padding: 0 var(--s-1_5);
    border-radius: var(--r-xs);
    background: var(--neutral-bg);
    color: var(--neutral-fg);
  }
  code.missing {
    background: var(--attn-bg);
    color: var(--attn-fg);
  }
  .limits {
    width: 100%;
    margin-top: var(--s-4);
    border-collapse: collapse;
    font: var(--t-mono);
    font-variant-numeric: tabular-nums;
    color: var(--text-2);
  }
  .limits th,
  .limits td {
    text-align: left;
    padding: var(--s-1_5) var(--s-2);
    border-bottom: 1px solid var(--border);
  }
  .limits thead th {
    font: var(--t-label);
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--muted);
  }
  .limits tbody th {
    display: flex;
    align-items: center;
    gap: var(--s-2);
    font-weight: 500;
    color: var(--text);
  }
  .exhausted td {
    color: var(--attn-fg);
  }
  .meter {
    width: 48px;
    height: 5px;
    border-radius: var(--r-pill);
    background: var(--border);
    overflow: hidden;
    display: inline-block;
  }
  .meter span {
    display: block;
    height: 100%;
    background: var(--muted);
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--s-3);
  }
  .headline {
    flex: 1;
    padding: var(--s-1_5) 10px;
    border-radius: var(--r-md);
    font-weight: 500;
    font-variant-numeric: tabular-nums;
  }
  .msg {
    margin: var(--s-3) 0 0;
    padding: var(--s-1_5) 10px;
    border-radius: var(--r-md);
  }
  .orgs {
    list-style: none;
    margin: var(--s-3) 0 0;
    padding: 0;
    display: flex;
    flex-direction: column;
  }
  .orgs li {
    display: flex;
    align-items: center;
    gap: var(--s-2);
    padding: var(--s-1_5) 0;
    border-bottom: 1px solid var(--border);
  }
  .orgs .glyph {
    background: transparent;
  }
  .org {
    font-weight: 500;
    color: var(--text);
  }
  .meta {
    margin-left: auto;
    font: var(--t-mono);
    color: var(--muted);
  }
</style>
