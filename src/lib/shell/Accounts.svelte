<script lang="ts">
  // Opt-in multi-account: gh's active account is always on; every other
  // signed-in account stays off until switched on here. Each org belongs to
  // exactly one account, and can be handed to another.
  import { onMount } from "svelte";
  import type { Api } from "../api";
  import type { AccountInfo } from "../bindings";

  let { api, onchange = () => {} }: { api: Api; onchange?: () => void } = $props();

  let accounts = $state<AccountInfo[] | null>(null);
  let failed = $state(false);
  let busy = $state(false);

  async function load() {
    const r = await api.listAccounts();
    if ("ok" in r) {
      accounts = r.ok;
      failed = false;
    } else failed = true;
  }
  let checking = $state(false);
  /** Reads gh's accounts again, e.g. after signing in from a terminal. */
  async function recheck() {
    checking = true;
    await load();
    checking = false;
    onchange();
  }
  onMount(() => {
    void load();
    // Coming back from the terminal where gh auth login was run re-reads it.
    const onFocus = () => void load();
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  });

  async function toggle(a: AccountInfo, on: boolean) {
    busy = true;
    const r = await api.setAccountEnabled(a.login, on);
    failed = !("ok" in r);
    // Turning one on lists its orgs (new ones stay off until picked).
    if (on && "ok" in r) await api.refreshOrgs();
    await load();
    busy = false;
    onchange();
  }

  async function handOver(org: string, to: string) {
    if (!to) return;
    busy = true;
    const r = await api.setOrgAccount(org, to);
    failed = !("ok" in r);
    await load();
    busy = false;
    onchange();
  }

  const extras = $derived((accounts ?? []).filter((a) => !a.active));
</script>

<div class="card" id="settings-accounts" data-testid="settings-accounts">
  <div class="head">
    <h2>GitHub accounts</h2>
    <button type="button" data-testid="accounts-recheck" disabled={checking || busy} onclick={recheck}>{checking ? "Checking…" : "Check again"}</button>
  </div>
  {#if accounts === null}
    <p class="hint">{failed ? "Accounts could not be read." : "Reading accounts…"}</p>
  {:else if accounts.length === 0}
    <p class="hint">No GitHub account is signed in. Run gh auth login in a terminal.</p>
  {:else}
    <ul class="accounts">
      {#each accounts as a (a.login)}
        <li data-account={a.login} data-testid={`account-${a.login}`}>
          <div class="who">
            <b>{a.login}</b>
            {#if a.active}<span class="tag">Active in gh, always on</span>{/if}
            {#if !a.signed_in}<span class="tag warn">Signed out of gh</span>{/if}
            <span class="orgs">{a.orgs.length ? a.orgs.join(", ") : "No orgs yet"}</span>
          </div>
          {#if !a.active}
            <label class="sw">
              <input type="checkbox" checked={a.enabled} disabled={busy || (!a.signed_in && !a.enabled)} onchange={(e) => toggle(a, e.currentTarget.checked)} />
              Sync {a.login}
            </label>
          {/if}
        </li>
      {/each}
    </ul>
    {#if extras.length === 0}
      <p class="hint">Only gh's active account syncs. Sign in to another with <code>gh auth login</code> and it appears here, switched off.</p>
    {:else}
      <p class="hint">An extra account syncs its own orgs and is "me" for its own pull requests. Turning it off also turns its orgs off. Tokens are read from gh when needed and kept in memory only.</p>
    {/if}
    {#if accounts.length > 1}
      <h3>Org owners</h3>
      <p class="hint">An org belongs to one account. Handing it over turns it off until you enable it again.</p>
      <ul class="owners">
        {#each accounts as a (a.login)}
          {#each a.orgs as org (org)}
            <li data-org={org}>
              <code>{org}</code>
              <select aria-label={`Account for ${org}`} value={a.login} disabled={busy} onchange={(e) => handOver(org, e.currentTarget.value === a.login ? "" : e.currentTarget.value)}>
                {#each accounts.filter((x) => x.signed_in) as x (x.login)}
                  <option value={x.login}>{x.login}</option>
                {/each}
              </select>
            </li>
          {/each}
        {/each}
      </ul>
    {/if}
    {#if failed}<p class="err" role="alert">That did not work. Check that gh is signed in to the account.</p>{/if}
  {/if}
</div>

<style>
  .head { display: flex; align-items: center; justify-content: space-between; gap: var(--s-3); }
  .accounts, .owners { list-style: none; margin: 0 0 var(--s-3); padding: 0; display: flex; flex-direction: column; gap: var(--s-2); }
  .accounts li, .owners li { display: flex; align-items: center; justify-content: space-between; gap: var(--s-3); padding: var(--s-2) var(--s-3); border: 1px solid var(--border); border-radius: var(--r-md); }
  .who { display: flex; flex-wrap: wrap; align-items: baseline; gap: var(--s-2); }
  .tag { font: var(--t-chip); padding: 1px 8px; border-radius: 999px; background: var(--border); color: var(--text-2); }
  .tag.warn { background: var(--attn-bg); color: var(--attn-fg); }
  .orgs { color: var(--muted); font-size: 12px; }
  .sw { display: flex; align-items: center; gap: var(--s-1_5); white-space: nowrap; }
  .hint { color: var(--text-2); font-size: 12.5px; margin: 0 0 var(--s-3); }
  .err { color: var(--fail-fg); }
  select { height: 30px; border: 1px solid var(--border-2); border-radius: var(--r-md); background: var(--surface); color: var(--text); padding: 0 var(--s-2); }
</style>
