<script lang="ts">
  // Org picker (U7/S5). The database decides: the list comes from list_orgs
  // (refresh_orgs when it is empty or on request), each toggle calls
  // set_org_enabled and then re-reads list_orgs. A toggle is optimistic and
  // reverted if the call fails; failures show fixed words per typed code.
  // R4: refresh_orgs returns the stored orgs at once and asks gh in the
  // background; the picker never waits on gh to render. It stays
  // "Refreshing…" until orgs://refreshed, then re-reads list_orgs and shows
  // the event's typed code if the refresh failed.
  import { onMount } from "svelte";
  import Icon from "../shell/Icon.svelte";
  import type { Api } from "../api";
  import type { Org } from "../bindings";
  import { orgListView, orgsErrorMessage, withEnabled, type Step } from "./picker";

  let {
    api,
    orgs,
    onOrgsChange,
    steps = [],
    onOpenStatus = () => {},
  }: {
    api: Api;
    orgs: Org[] | null;
    onOrgsChange: (o: Org[]) => void;
    steps?: Step[];
    onOpenStatus?: () => void;
  } = $props();

  const STEP_ICON = { done: "cc", current: "pend", todo: "pend", attention: "warn" } as const;
  const STEP_WORD = { done: "done", current: "current", todo: "todo", attention: "needs attention" } as const;

  const view = $derived(orgListView(orgs));
  // Toggles still in flight, with the value the user chose. A list_orgs
  // re-read that lands while another toggle is pending keeps that choice,
  // and an older re-read never overwrites a newer one.
  let chosen: Record<string, boolean> = {};
  let readSeq = 0;
  let appliedSeq = 0;

  function applyRead(list: Org[], seq: number) {
    if (seq < appliedSeq) return; // a newer re-read already landed
    appliedSeq = seq;
    let next = list;
    for (const [login, enabled] of Object.entries(chosen)) next = withEnabled(next, login, enabled);
    onOrgsChange(next);
  }
  let loading = $state(false);
  let refreshing = $state(false);
  let pending = $state<Record<string, boolean>>({});
  let message = $state<string | null>(null);

  async function refreshFromGitHub() {
    if (refreshing) return;
    refreshing = true;
    message = null;
    try {
      const seq = ++readSeq;
      const r = await api.refreshOrgs();
      // The stored orgs, at once. Keeps a pending toggle's choice, like a
      // list_orgs re-read; refreshing ends on orgs://refreshed.
      if ("ok" in r && Array.isArray(r.ok)) applyRead(r.ok, seq);
      else {
        message = `Couldn't refresh orgs: ${orgsErrorMessage("error" in r ? r.error : null)}`;
        refreshing = false;
      }
    } catch {
      message = `Couldn't refresh orgs: ${orgsErrorMessage(null)}`;
      refreshing = false;
    }
  }

  /** orgs://refreshed: the background fetch ended; the database decides. */
  async function onRefreshed(ev: { ok: boolean; error?: unknown }) {
    refreshing = false;
    if (!ev.ok) message = `Couldn't refresh orgs: ${orgsErrorMessage(ev.error ?? null)}`;
    try {
      const seq = ++readSeq;
      const r = await api.listOrgs();
      if ("ok" in r && Array.isArray(r.ok)) applyRead(r.ok, seq);
    } catch {
      // keep the list shown
    }
  }

  async function load() {
    loading = true;
    try {
      const r = await api.listOrgs();
      if ("ok" in r && Array.isArray(r.ok)) {
        onOrgsChange(r.ok);
        if (r.ok.length === 0) void refreshFromGitHub();
      } else {
        message = `Couldn't read stored orgs: ${orgsErrorMessage("error" in r ? r.error : null)}`;
      }
    } catch {
      message = `Couldn't read stored orgs: ${orgsErrorMessage(null)}`;
    } finally {
      loading = false;
    }
  }

  async function toggle(login: string, enabled: boolean, label: string) {
    if (pending[login]) return; // double-click safe even before the DOM disables it
    pending = { ...pending, [login]: true };
    chosen = { ...chosen, [login]: enabled };
    message = null;
    onOrgsChange(withEnabled(orgs ?? [], login, enabled));
    let failed: unknown = null;
    try {
      const r = await api.setOrgEnabled(login, enabled);
      if (!("ok" in r)) failed = "error" in r ? r.error : "Unknown";
    } catch {
      failed = "Unknown";
    }
    const { [login]: _c, ...restChosen } = chosen;
    chosen = restChosen;
    if (failed !== null) {
      onOrgsChange(withEnabled(orgs ?? [], login, !enabled));
      message = `Couldn't ${enabled ? "enable" : "disable"} ${label}: ${orgsErrorMessage(failed)}`;
    } else {
      try {
        const seq = ++readSeq;
        const r = await api.listOrgs();
        if ("ok" in r && Array.isArray(r.ok)) applyRead(r.ok, seq);
      } catch {
        // keep the confirmed optimistic state
      }
    }
    const { [login]: _, ...rest } = pending;
    pending = rest;
  }

  onMount(() => {
    let alive = true;
    let off: (() => void) | null = null;
    api
      .onOrgsRefreshed((ev) => {
        if (alive) void onRefreshed(ev);
      })
      .then((u) => (alive ? (off = u) : u()))
      .catch(() => {});
    load();
    return () => {
      alive = false;
      off?.();
    };
  });
</script>

<div class="screen">
  <h1>Pick your orgs</h1>
  <p class="lead">Only enabled orgs are synced, and new ones start disabled. Your own account is listed too, for repos in your personal space.</p>

  {#if steps.length}
    <ol class="steps" aria-label="Setup steps">
      {#each steps as s, i (s.id)}
        <li class="step {s.state}" data-step={s.id} data-state={s.state} aria-current={s.state === "current" ? "step" : undefined}>
          <span class="num"><Icon name={STEP_ICON[s.state]} size={14} />Step {i + 1} · {STEP_WORD[s.state]}</span>
          <b>{s.title}</b>
          <span class="detail">{s.detail}</span>
          {#if s.id !== "orgs"}
            <button type="button" class="link" onclick={onOpenStatus}>Open status</button>
          {/if}
        </li>
      {/each}
    </ol>
  {/if}

  <section class="card" aria-labelledby="orgs-h">
    <div class="head">
      <h2 id="orgs-h">Your orgs</h2>
      <span class="count" data-testid="orgs-count">{view.enabledCount} of {view.rows.length} enabled</span>
      <button type="button" onclick={refreshFromGitHub} disabled={refreshing} aria-busy={refreshing}>
        <Icon name="sync" size={14} />{refreshing ? "Refreshing…" : "Refresh from GitHub"}
      </button>
    </div>

    {#if message}
      <p class="msg" role="alert" data-testid="orgs-msg">{message}</p>
    {/if}

    {#if view.rows.length === 0}
      <p class="empty" data-testid="orgs-empty">
        {loading || refreshing ? "Loading orgs…" : "No orgs yet. This list comes from the accounts signed in to the GitHub CLI. Press Refresh from GitHub to fetch it; if it stays empty, run gh auth login in a terminal first."}
      </p>
    {:else}
      <ul class="orgs" data-testid="org-list">
        {#each view.rows as o, i (o.toggleable ? o.login.toLowerCase() : `#${i}`)}
          <li>
            <span class="name">{o.label}{#if o.personal} <span class="scope">(User scope)</span>{/if}</span>
            <button
              type="button"
              role="switch"
              class="switch"
              aria-checked={o.enabled}
              aria-label="Sync {o.label}"
              disabled={!o.toggleable || !!pending[o.login]}
              onclick={() => toggle(o.login, !o.enabled, o.label)}
            ><span class="knob"></span></button>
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
    gap: var(--s-4);
  }
  h1 {
    margin: 0;
    font: var(--t-count); font-size: 44px; line-height: 1.1; letter-spacing: -0.02em;
    color: var(--text);
  }
  .lead {
    margin: 0;
    color: var(--muted);
  }
  .steps {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: var(--s-3);
  }
  .step {
    display: flex;
    flex-direction: column;
    gap: var(--s-1);
    padding: var(--s-3);
    border-radius: var(--r-lg);
    border: 1px solid var(--border);
    background: var(--surface);
    color: var(--text-2);
  }
  .step.current {
    box-shadow: inset 0 0 0 1px var(--needs);
  }
  .step b {
    color: var(--text);
    font-weight: 600;
  }
  .num {
    display: inline-flex;
    align-items: center;
    gap: var(--s-1_5);
    font: var(--t-label);
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--muted);
  }
  .step.done .num {
    color: var(--ok-fg);
  }
  .step.attention {
    box-shadow: inset 0 0 0 1px var(--attn-fg);
  }
  .step.attention .num {
    color: var(--attn-fg);
  }
  .detail {
    font-size: 12px;
  }
  .card {
    padding: var(--s-4);
    border-radius: var(--r-lg);
    border: 1px solid var(--border);
    background: var(--surface);
  }
  .head {
    display: flex;
    align-items: center;
    gap: var(--s-3);
  }
  h2 {
    margin: 0;
    font: var(--t-heading);
    color: var(--text);
  }
  .count {
    margin-right: auto;
    font: var(--t-mono);
    color: var(--muted);
  }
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
  button:disabled {
    opacity: 0.6;
    cursor: default;
  }
  button.link {
    align-self: flex-start;
    height: auto;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--needs-fg);
    font-size: 12px;
  }
  .msg {
    margin: var(--s-3) 0 0;
    padding: var(--s-1_5) 10px;
    border-radius: var(--r-md);
    background: var(--fail-bg);
    color: var(--fail-fg);
  }
  .empty {
    margin: var(--s-3) 0 0;
    color: var(--muted);
  }
  .orgs {
    list-style: none;
    margin: var(--s-3) 0 0;
    padding: 0;
  }
  .orgs li {
    display: flex;
    align-items: center;
    gap: var(--s-3);
    padding: var(--s-2) 0;
    border-bottom: 1px solid var(--border);
  }
  .scope { color: var(--muted); font-weight: 400; margin-left: var(--s-1); }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 500;
    color: var(--text);
  }
  .switch {
    width: 34px;
    height: 20px;
    padding: 2px;
    border: 0;
    border-radius: var(--r-pill);
    background: var(--off);
    justify-content: flex-start;
  }
  .switch[aria-checked="true"] {
    background: var(--needs);
    justify-content: flex-end;
  }
  .knob {
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: var(--surface);
  }
</style>
