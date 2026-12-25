<script lang="ts">
  // Reviewers panel (U10, item 118): every user, team and bot asked to review
  // or who reviewed, with the state of their latest submitted review. On my own
  // PR I can ask who reviewed it to look again (U80).
  import type { Participant, Review } from "../../bindings";
  import DetailSection from "./DetailSection.svelte";
  import Avatar from "../../ui/Avatar.svelte";
  import { reviewerRows, reviewStateLabel } from "./reviewers";

  let {
    participants = [],
    reviews = [],
    author = null,
    onask = null,
  }: {
    participants?: readonly Participant[];
    reviews?: readonly Review[];
    /** The PR's author, who is not asked. */
    author?: string | null;
    /** Asks someone to look again; resolves with why not, or null. */
    onask?: ((login: string) => Promise<string | null>) | null;
  } = $props();

  // Asked just now, until the sync brings a new list.
  let told = $state.raw<{ from: readonly Participant[]; logins: string[] } | null>(null);
  const asked = $derived(told?.from === participants ? told.logins : []);
  let busy = $state<string | null>(null);
  let problem = $state<{ login: string; why: string } | null>(null);
  async function ask(login: string) {
    if (!onask || busy) return;
    busy = login;
    const from = participants;
    const why = await onask(login);
    busy = null;
    problem = why === null ? null : { login, why };
    if (why === null) told = { from, logins: [...asked, login] };
  }

  const rows = $derived(reviewerRows(participants, reviews));
  const KIND_LABEL = { user: "User", team: "Team", bot: "Bot" } as const;
</script>

<DetailSection id="reviewers" title="Reviewers">
  {#if rows.length}
    <ul class="reviewers" data-testid="detail-reviewers">
      {#each rows as r (r.login)}
        <li class="reviewer" data-testid="reviewer" data-login={r.login} data-kind={r.kind} data-state={r.state}>
          <Avatar actor={{ kind: r.kind, login: r.login }} size={22} />
          <span class="login" title={r.login}>{r.login}</span>
          <span class="kind" data-testid="reviewer-kind">{KIND_LABEL[r.kind]}</span>
          <span class="state st-{r.state.toLowerCase()}" data-testid="reviewer-state">{reviewStateLabel(r.state)}</span>
          {#if (r.requested && r.state !== "REQUESTED") || asked.includes(r.login)}<span class="again" data-testid="reviewer-asked">Asked again</span>
          {:else if onask && r.canAsk && r.login.toLowerCase() !== author?.toLowerCase()}
            <button type="button" class="btn sm" data-testid="ask-again" disabled={busy !== null} title="Requests a new review from {r.login} on GitHub, at once" onclick={() => void ask(r.login)}>{busy === r.login ? "Asking…" : "Ask again"}</button>
          {/if}
          {#if problem?.login === r.login}<p class="bad" role="alert">{problem.why}</p>{/if}
        </li>
      {/each}
    </ul>
  {:else}
    <p class="none" data-testid="detail-reviewers-empty">No reviewers.</p>
  {/if}
</DetailSection>

<style>
  /* Hundreds of reviewers scroll inside the panel instead of stretching the column. */
  .reviewers { margin: 0; padding: 0; list-style: none; max-height: min(60vh, 560px); overflow-y: auto; scrollbar-width: thin; }
  .reviewer { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s-2); padding: var(--s-2) 0; border-bottom: 1px solid var(--border); font: var(--t-body); }
  .reviewer:last-child { border-bottom: 0; }
  .login { min-width: 0; flex: 1 1 8ch; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-weight: 500; }
  .kind { flex: none; white-space: nowrap; padding: 0 var(--s-2); border: 1px solid var(--border); border-radius: var(--r-pill); font: var(--t-chip); color: var(--muted); }
  .state {
    flex: none;
    margin-left: auto;
    padding: 1px var(--s-2);
    border-radius: var(--r-sm);
    background: var(--neutral-bg);
    color: var(--neutral-fg);
    font: var(--t-chip);
    font-weight: 600;
    white-space: nowrap;
  }
  .state.st-approved { background: var(--ok-bg); color: var(--ok-fg); }
  .state.st-changes_requested { background: var(--fail-bg); color: var(--fail-fg); }
  .state.st-requested, .state.st-pending { background: var(--needs-bg); color: var(--needs-fg); }
  .again { flex: none; color: var(--needs-fg); font: var(--t-chip); }
  .bad { flex-basis: 100%; margin: 0; color: var(--fail-fg); }
  .none { margin: 0; color: var(--muted); font: var(--t-body); }
</style>
