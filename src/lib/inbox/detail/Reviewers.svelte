<script lang="ts">
  // Reviewers panel (U10, item 118): every user, team and bot asked to review
  // or who reviewed, with the state of their latest submitted review.
  import type { Participant, Review } from "../../bindings";
  import DetailSection from "./DetailSection.svelte";
  import Avatar from "../../ui/Avatar.svelte";
  import { reviewerRows, reviewStateLabel } from "./reviewers";

  let { participants = [], reviews = [] }: { participants?: readonly Participant[]; reviews?: readonly Review[] } =
    $props();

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
  .reviewer { display: flex; align-items: center; gap: var(--s-2); padding: var(--s-2) 0; border-bottom: 1px solid var(--border); font: var(--t-body); }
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
  .none { margin: 0; color: var(--muted); font: var(--t-body); }
</style>
