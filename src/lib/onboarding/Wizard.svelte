<script lang="ts">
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
    onrecheck = () => {},
    ontoggleorg = () => {},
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
    onrecheck?: () => void;
    ontoggleorg?: (login: string, on: boolean) => void;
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
  <h2 id="wizard-title">Welcome to Octoloco</h2>

  <ol data-testid="wizard-steps">
    {#each STEPS as s, i (s.id)}
      <li data-step={s.id} aria-current={i === index ? "step" : undefined}>{i + 1}. {s.title}</li>
    {/each}
  </ol>

  <div data-testid="wizard-body" data-step={current.id}>
    {#if current.id === "gh"}
      <p data-testid="gh-detail">{ghDetail}</p>
      <button type="button" onclick={onrecheck}>Check again</button>
    {:else if current.id === "orgs"}
      <ul>
        {#each orgs as o (o.login)}
          <li>
            <label>
              <input type="checkbox" checked={o.enabled} onchange={(e) => ontoggleorg(o.login, e.currentTarget.checked)} />
              {o.login}
            </label>
          </li>
        {/each}
      </ul>
    {:else if current.id === "clones"}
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
      <button type="button" onclick={onsync}>Start sync</button>
    {/if}
  </div>

  <div class="nav">
    {#if index > 0}
      <button type="button" onclick={() => (index -= 1)}>Back</button>
    {/if}
    {#if last}
      <button type="button" disabled={!canAdvance} onclick={onfinish}>Finish</button>
    {:else}
      <button type="button" disabled={!canAdvance} onclick={() => (index += 1)}>Next</button>
    {/if}
  </div>
</section>
