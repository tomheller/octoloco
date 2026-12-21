<script lang="ts">
  import Icon from "../shell/Icon.svelte";
  // U7: the first-run wizard. Four steps in order: gh check, org pick, clone
  // folders (scanned and matched to repos), first sync. The parent supplies
  // each step's facts and handlers; Finish hands control back so the app can
  // show the inbox.
  export type CloneFolder = { path: string; matched: number };
  export type StepId = "gh" | "orgs" | "clones" | "sync";

  let {
    ghOk = false,
    ghDetail = "Not checked yet",
    orgs = [],
    folders = [],
    syncDone = false,
    syncDetail = "Waiting for an enabled org",
    syncProgress = null,
    codeRoot = "~/code",
    pendingClones = 0,
    cloneProgress = null,
    onroot = () => {},
    cloneFailed = [],
    cloneStopped = null,
    onclonepending = () => {},
    onretryfailed = () => {},
    onrecheck = () => {},
    ontoggleorg = () => {},
    accounts = [],
    onaccount = () => {},
    onscan = () => {},
    onsync = () => {},
    onfinish = () => {},
  }: {
    ghOk?: boolean;
    ghDetail?: string;
    orgs?: Array<{ login: string; enabled: boolean }>;
    /** Scanned clone folders with how many repos each matched. */
    folders?: CloneFolder[];
    syncDone?: boolean;
    syncDetail?: string;
    /** Orgs finished of orgs in the running first sync; null when none is running. */
    syncProgress?: { done: number; total: number } | null;
    /** Where clones go: <code root>/<org>/<repo>. */
    codeRoot?: string;
    /** After the first sync: repos with open PRs that are not cloned yet. */
    pendingClones?: number;
    /** Clones finished of clones started, while "Clone them" runs. */
    cloneProgress?: { done: number; total: number } | null;
    onroot?: (root: string) => void;
    /** Clones that failed in "Clone them", with a plain reason each. */
    cloneFailed?: Array<{ name: string; reason: string }>;
    /** Why "Clone them" stopped early (credentials, disk), or null. */
    cloneStopped?: string | null;
    onclonepending?: () => void;
    /** Retry the failed clones: over SSH, or over HTTPS when `ssh` is false. */
    onretryfailed?: (ssh: boolean) => void;
    onrecheck?: () => void;
    ontoggleorg?: (login: string, on: boolean) => void;
    /** The gh accounts; with two or more, extras can be switched on here. */
    accounts?: Array<{ login: string; active: boolean; enabled: boolean; signed_in: boolean; orgs: string[] }>;
    onaccount?: (login: string, on: boolean) => void;
    onscan?: () => void;
    onsync?: () => void;
    onfinish?: () => void;
  } = $props();

  const STEPS: Array<{ id: StepId; title: string }> = [
    { id: "gh", title: "Check the GitHub CLI" },
    { id: "orgs", title: "Pick your orgs" },
    { id: "clones", title: "Find your clones" },
    { id: "sync", title: "First sync" },
  ];

  let index = $state(0);
  const current = $derived(STEPS[index]);
  const canAdvance = $derived(
    current.id === "gh" ? ghOk : current.id === "orgs" ? orgs.some((o) => o.enabled) : current.id === "clones" ? true : syncDone,
  );
  const last = $derived(index === STEPS.length - 1);
</script>

<section class="wizard" aria-labelledby="wizard-title" data-testid="wizard">
  <div class="hero">
    <span class="logo"><Icon name="check" size={20} /></span>
    <h2 id="wizard-title">Welcome to Octoloco</h2>
    <p>Four quick steps. Everything stays on this machine; Octoloco only reads from GitHub.</p>
  </div>

  <ol data-testid="wizard-steps">
    {#each STEPS as s, i (s.id)}
      <li data-step={s.id} class:done={i < index} aria-current={i === index ? "step" : undefined}>
        <span class="dot">{#if i < index}<Icon name="check" size={11} />{:else}{i + 1}{/if}</span>{i + 1}. {s.title}
      </li>
    {/each}
  </ol>

  <div class="card" data-testid="wizard-body" data-step={current.id}>
    <h3>{current.title}</h3>
    {#if current.id === "gh"}
      <p data-testid="gh-detail">{ghDetail}</p>
      {#if !ghOk}
        <div class="tip">
          <span class="tip-h"><Icon name="warn" size={14} />If not signed in</span>
          <code class="cmd">gh auth login</code>
          <span class="tip-b">Run it in a terminal, then check again.</span>
        </div>
      {/if}
      <button type="button" onclick={onrecheck}>Check again</button>
    {:else if current.id === "orgs"}
      {#if accounts.filter((a) => a.signed_in).length > 1}
        <div class="accts" data-testid="wizard-accounts">
          <p class="hint">More than one GitHub account is signed in. Only the active one syncs unless you switch another on; its orgs then appear below.</p>
          {#each accounts.filter((a) => a.signed_in) as a (a.login)}
            {#if a.active}
              <span class="acct-row"><b>{a.login}</b> active in gh, always on</span>
            {:else}
              <label class="acct-row">
                <input type="checkbox" checked={a.enabled} onchange={(e) => onaccount(a.login, e.currentTarget.checked)} />
                Sync <b>{a.login}</b>
              </label>
            {/if}
          {/each}
        </div>
      {/if}
      <ul>
        {#each orgs as o (o.login)}
          <li>
            <label>
              <input type="checkbox" checked={o.enabled} onchange={(e) => ontoggleorg(o.login, e.currentTarget.checked)} />
              {o.login}
              {#if accounts.filter((a) => a.signed_in).length > 1}
                <span class="owner" data-testid="org-account">{accounts.find((a) => a.orgs.some((x) => x.toLowerCase() === o.login.toLowerCase()))?.login ?? ""}</span>
              {/if}
            </label>
          </li>
        {/each}
      </ul>
    {:else if current.id === "clones"}
      <label class="root">Code root
        <input type="text" value={codeRoot} onchange={(e) => onroot(e.currentTarget.value.trim())} aria-describedby="wiz-root-hint" />
      </label>
      <p id="wiz-root-hint" class="hint" data-testid="wizard-root-hint">New clones go to {codeRoot}/&lt;org&gt;/&lt;repo&gt;; worktrees go next to each clone in &lt;repo&gt;.worktrees.</p>
      <button type="button" onclick={onscan}>Scan clone folders</button>
      {#if folders.length === 0}
        <p>No folders scanned yet.</p>
      {:else}
        <ul data-testid="clone-folders">
          {#each folders as f (f.path)}
            <li data-testid="clone-folder"><code>{f.path}</code> <span>{f.matched} {f.matched === 1 ? "repo" : "repos"} matched</span></li>
          {/each}
        </ul>
      {/if}
    {:else}
      <p data-testid="sync-detail">{syncDetail}</p>
      {#if syncProgress}
        {@const pct = Math.min(100, Math.round((syncProgress.done / Math.max(1, syncProgress.total)) * 100))}
        <div class="prog">
          <span class="prog-h"><span>Caching open pull requests</span><b>{pct}%</b></span>
          <span class="bar" role="progressbar" aria-label="First sync" aria-valuenow={pct} aria-valuemin="0" aria-valuemax="100"><span style="width: {pct}%"></span></span>
        </div>
      {/if}
      <button type="button" onclick={onsync}>Start sync</button>
      {#if syncDone && (pendingClones > 0 || cloneProgress || cloneFailed.length > 0)}
        <div class="clones" data-testid="wizard-clones">
          {#if cloneProgress}
            <span>Cloned {cloneProgress.done} of {cloneProgress.total}…</span>
          {:else if cloneFailed.length > 0}
            <div class="summary" data-testid="wizard-clone-summary">
              <b>{cloneFailed.length} clone{cloneFailed.length === 1 ? "" : "s"} failed.</b>
              {#if cloneStopped}<span>{cloneStopped}</span>{/if}
              <ul>
                {#each cloneFailed as f (f.name)}<li><code>{f.name}</code> {f.reason}</li>{/each}
              </ul>
              <span class="row">
                <button type="button" data-testid="wizard-retry-failed" onclick={() => onretryfailed(true)}>Retry failed</button>
                <button type="button" data-testid="wizard-retry-https" onclick={() => onretryfailed(false)}>Retry over HTTPS</button>
                <span class="note">You can also continue and clone from Repos later.</span>
              </span>
            </div>
          {:else}
            <span>{pendingClones} repo{pendingClones === 1 ? "" : "s"} with open PRs {pendingClones === 1 ? "is" : "are"} not cloned yet.</span>
            <button type="button" data-testid="wizard-clone-them" onclick={onclonepending}>Clone {pendingClones === 1 ? "it" : "them"}</button>
          {/if}
        </div>
      {/if}
    {/if}
  </div>

  <div class="nav">
    {#if index > 0}
      <button type="button" onclick={() => (index -= 1)}>Back</button>
    {/if}
    {#if last}
      <button type="button" class="primary" disabled={!canAdvance} onclick={onfinish}>Finish</button>
    {:else}
      <button type="button" class="primary" disabled={!canAdvance} onclick={() => (index += 1)}>Next</button>
    {/if}
  </div>
</section>

<style>
  .wizard { max-width: 560px; margin: 0 auto; padding: 48px var(--s-5); display: flex; flex-direction: column; gap: var(--s-5); color: var(--text); font: var(--t-body); }
  .hero { display: flex; flex-direction: column; align-items: center; gap: 10px; text-align: center; }
  .logo { width: 40px; height: 40px; border-radius: 11px; background: var(--primary); color: var(--on-primary); display: inline-flex; align-items: center; justify-content: center; }
  h2 { margin: 0; font: var(--t-count); font-size: 48px; line-height: 1; letter-spacing: -0.02em; }
  .hero p { margin: 0; font-size: 14px; color: var(--text-2); }
  ol { list-style: none; margin: 0; padding: 0; display: flex; flex-wrap: wrap; justify-content: center; gap: var(--s-2); }
  ol li { display: inline-flex; align-items: center; gap: 6px; padding: 4px 10px 4px 4px; border-radius: var(--r-pill); border: 1px solid var(--border); background: var(--surface); color: var(--muted); font-size: 12px; font-weight: 600; }
  ol li[aria-current="step"] { border: 1.5px solid var(--needs); box-shadow: 0 0 0 3px var(--needs-bg); color: var(--needs-fg); }
  ol li.done { color: var(--ok-fg); }
  .dot { width: 18px; height: 18px; border-radius: 50%; background: var(--bg); display: inline-flex; align-items: center; justify-content: center; font-size: 10px; }
  .done .dot { background: var(--ok-bg); }
  [aria-current="step"] .dot { background: var(--needs-bg); }
  .card { border-radius: 14px; background: var(--surface); border: 1px solid var(--border); padding: 20px; display: flex; flex-direction: column; gap: 14px; }
  h3 { margin: 0; font-size: 16px; font-weight: 650; }
  .card :global(p) { margin: 0; color: var(--text-2); }
  .card :global(ul) { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 6px; }
  .card :global(ul li) { display: flex; align-items: center; gap: 8px; min-height: 36px; padding: 0 10px; border-radius: var(--r-md); background: var(--bg); }
  .card :global(label) { display: flex; align-items: center; gap: 10px; width: 100%; accent-color: var(--needs); }
  .card :global(code) { font-family: var(--font-mono); font-size: 12px; }
  .card :global(li span) { margin-left: auto; font-size: 11.5px; color: var(--ok-fg); }
  button { height: 34px; padding: 0 14px; border-radius: var(--r-md); border: 1px solid var(--border); background: var(--surface); color: var(--text-2); font: inherit; font-size: 12.5px; cursor: pointer; align-self: flex-start; }
  button:disabled { opacity: 0.5; cursor: default; }
  .nav { display: flex; justify-content: space-between; gap: var(--s-2); }
  .nav button:only-child { margin-left: auto; }
  .nav button { align-self: auto; }
  .tip { padding: 12px; border-radius: 10px; background: var(--attn-bg); display: flex; flex-direction: column; gap: 8px; }
  .tip-h { display: flex; align-items: center; gap: 6px; font-size: 12px; font-weight: 600; color: var(--attn-fg); }
  .tip .cmd { display: block; padding: 6px 8px; border-radius: var(--r-sm); background: var(--surface); }
  .tip-b { font-size: 12px; color: var(--text-2); }
  .prog { display: flex; flex-direction: column; gap: 6px; }
  .prog-h { display: flex; justify-content: space-between; font-size: 12px; color: var(--text-2); }
  .prog-h b { font-weight: 600; font-variant-numeric: tabular-nums; }
  .bar { display: block; height: 6px; border-radius: 3px; background: var(--border); overflow: hidden; }
  .bar span { display: block; height: 100%; background: var(--primary); }
  .root { display: flex; flex-direction: column; gap: 6px; font-size: 12px; font-weight: 600; color: var(--text-2); }
  .root input { height: 32px; padding: 0 10px; border-radius: 7px; border: 1px solid var(--border-2); font-family: var(--font-mono); font-size: 12px; color: var(--text); background: var(--surface); }
  .hint { font-size: 12px; color: var(--muted); }
  .clones { display: flex; align-items: center; gap: var(--s-3); padding: 10px 12px; border-radius: 10px; background: var(--needs-bg); color: var(--needs-fg); font-size: 12.5px; }
  .summary { display: flex; flex-direction: column; gap: 8px; width: 100%; }
  .summary ul { margin: 0; padding: 0; list-style: none; display: flex; flex-direction: column; gap: 4px; }
  .summary li { font-size: 12px; background: transparent !important; padding: 0 !important; min-height: 0 !important; display: block !important; }
  .summary .row { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
  .summary .note { font-size: 12px; opacity: 0.85; }
  .accts { display: flex; flex-direction: column; gap: 6px; margin-bottom: 12px; }
  .acct-row { display: flex; align-items: center; gap: 8px; font-size: 13px; }
  .owner { margin-left: 8px; font-size: 11.5px; color: var(--muted); }
  .primary { background: var(--primary); color: var(--on-primary); border: 0; font-weight: 600; }
</style>
