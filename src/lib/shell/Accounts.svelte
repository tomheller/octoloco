<script lang="ts">
  // Opt-in multi-account: gh's active account is always on; every other
  // signed-in account stays off until switched on here. Each org belongs to
  // exactly one account, and can be handed to another.
  import { onMount } from "svelte";
  import type { Api } from "../api";
  import type { AccountInfo } from "../bindings";
  import { orgsErrorMessage } from "../orgs/picker";
  import Select from "../ui/Select.svelte";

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
    // Orgs are read in the background: how it went shows when it ends.
    let off: (() => void) | undefined;
    let gone = false;
    void api.onOrgsRefreshed(() => void load()).then((u) => (gone ? u() : (off = u)));
    return () => {
      gone = true;
      window.removeEventListener("focus", onFocus);
      off?.();
    };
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

<section class="card" id="settings-accounts" data-testid="settings-accounts" aria-labelledby="h-accounts">
  <div class="card-h head">
    <div>
      <h2 id="h-accounts">GitHub accounts</h2>
      <p class="sub">Only gh's active account syncs until you switch another on.</p>
    </div>
    <button type="button" class="btn" data-testid="accounts-recheck" disabled={checking || busy} onclick={recheck}>{checking ? "Checking…" : "Check again"}</button>
  </div>
  {#if accounts === null}
    <div class="srow"><p class="help">{failed ? "Accounts could not be read." : "Reading accounts…"}</p></div>
  {:else if accounts.length === 0}
    <div class="srow"><p class="help">No GitHub account is signed in. Run <code>gh auth login</code> in a terminal, then press Check again.</p></div>
  {:else}
    {#each accounts as a (a.login)}
      <div class="srow" data-account={a.login} data-testid={`account-${a.login}`}>
        <div class="lab">
          <span class="name who">
            {a.login}
            {#if a.active}<span class="tag">Active in gh, always on</span>{/if}
            {#if !a.signed_in}<span class="tag warn">Signed out of gh</span>{/if}
          </span>
          <p class="help">{a.orgs.length ? a.orgs.join(", ") : "No orgs yet"}</p>
          {#if a.error}<p class="err" role="alert" data-testid="account-error">Its orgs could not be read. {orgsErrorMessage(a.error)}</p>{/if}
        </div>
        {#if !a.active}
          <div class="ctl">
            <label class="swl" for={`acc-${a.login}`}>Sync {a.login}</label>
            <input id={`acc-${a.login}`} class="switch" type="checkbox" checked={a.enabled} disabled={busy || (!a.signed_in && !a.enabled)} onchange={(e) => toggle(a, e.currentTarget.checked)} />
          </div>
        {/if}
      </div>
    {/each}
    <div class="srow notice">
      <p class="help">
        {#if extras.length === 0}
          Sign in to another account with <code>gh auth login</code> and it appears here, switched off.
        {:else}
          An extra account syncs its own orgs and is "me" for its own pull requests. Turning it off also turns its orgs off. Tokens are read from gh when needed and kept in memory only.
        {/if}
      </p>
    </div>
    {#if accounts.length > 1}
      <div class="owners-h"><h3>Org owners</h3><p class="help">An org belongs to one account. Handing it over turns it off until you enable it again.</p></div>
      {#each accounts as a (a.login)}
        {#each a.orgs as org (org)}
          <div class="srow" data-org={org}>
            <div class="lab"><code class="name mono">{org}</code></div>
            <div class="ctl">
              <Select label={`Account for ${org}`} options={accounts.filter((x) => x.signed_in).map((x) => ({ value: x.login, label: x.login }))} value={a.login} disabled={busy} onchange={(v) => handOver(org, v === a.login ? "" : v)} />
            </div>
          </div>
        {/each}
      {/each}
    {/if}
    {#if failed}<div class="srow"><p class="err" role="alert">That did not work. Check that gh is signed in to the account.</p></div>{/if}
  {/if}
</section>

<style>
  .head { display: flex; align-items: center; justify-content: space-between; gap: var(--s-3); }
  .who { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s-2); }
  .tag { font: var(--t-chip); font-weight: 500; padding: 1px 8px; border-radius: var(--r-pill); background: var(--neutral-bg); color: var(--neutral-fg); }
  .tag.warn { background: var(--attn-bg); color: var(--attn-fg); }
  .swl { font-size: 12.5px; color: var(--text-2); }
  .owners-h { padding: var(--s-3) var(--s-5) var(--s-1); border-top: 1px solid var(--border); }
  .owners-h h3 { font: var(--t-label); text-transform: uppercase; letter-spacing: 0.06em; margin: 0; color: var(--muted); }
  .err { color: var(--fail-fg); margin: 0; }
  code { font: var(--t-mono); }
</style>
