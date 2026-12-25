<script lang="ts">
  // Finish review (U63): what goes to GitHub, in one look, and the one button
  // that sends it. Or only a mark on this machine.
  import type { ReviewDraft_Serialize, ReviewVerdict, SubmitError } from "../bindings";
  import Icon from "../shell/Icon.svelte";
  import Popover from "../ui/Popover.svelte";
  import { gist } from "./suggest";
  import { placeName } from "./anchor";

  export type Choice = ReviewVerdict | "Mark";

  let {
    anchor,
    account,
    own,
    drafts,
    unchecked,
    summary = $bindable(),
    choice = $bindable(),
    sending,
    error,
    onsummary,
    onshow,
    onunchecked,
    ondelete,
    onsubmit,
    onreload,
    onclose,
  }: {
    anchor: HTMLElement | null | undefined;
    /** The repo and number the review goes to. */
    account: string;
    own: boolean;
    drafts: readonly ReviewDraft_Serialize[];
    /** How many comments an assistant staged that are not checked (U82). */
    unchecked: number;
    summary: string;
    choice: Choice;
    sending: boolean;
    error: SubmitError | "Unknown" | null;
    onsummary: () => void;
    onshow: (d: ReviewDraft_Serialize) => void;
    onunchecked: () => void;
    ondelete: (d: ReviewDraft_Serialize) => void;
    onsubmit: (anyway: boolean) => void;
    onreload: () => void;
    onclose: () => void;
  } = $props();

  const CHOICES: ReadonlyArray<{ id: Choice; name: string; what: string; go: string }> = [
    { id: "Comment", name: "Comment", what: "Say something without a verdict.", go: "Send comments" },
    { id: "Approve", name: "Approve", what: "This can be merged.", go: "Approve" },
    { id: "RequestChanges", name: "Request changes", what: "This needs work before it is merged.", go: "Request changes" },
    { id: "Mark", name: "Only mark as reviewed", what: "Stays on this machine. Next time you see what changed since.", go: "Mark as reviewed" },
  ];
  const WHY: Record<SubmitError | "Unknown", string> = {
    NotSent: "GitHub could not be reached. Nothing was sent, and your comments are still here.",
    GhMissing: "The gh command was not found. Nothing was sent.",
    NotAllowed: "gh is not signed in for this repo, or your account may not review here. Nothing was sent.",
    WrongAccount: "gh is signed in as another account than this repo uses. Nothing was sent.",
    Moved: "New commits arrived since you opened this. Nothing was sent yet.",
    PendingThere: "You have a review on GitHub that is not submitted. Submit or discard it there first, then try again.",
    OwnPr: "GitHub does not let you approve or request changes on your own pull request.",
    BadPlace: "GitHub did not accept the place of one of the comments. Nothing was sent. Put that comment on the whole file and try again.",
    Refused: "GitHub refused the review. Nothing was sent.",
    LeftPending: "Sending failed halfway. An unsubmitted review is left on GitHub that only you can see. Discard it there before you try again.",
    Unsure: "The connection broke while sending. Look at the pull request on GitHub before you try again: the review may be there.",
    Empty: "Write a summary or a comment first.",
    Unplaced: "One of your comments has lost its place. Put it on the whole file or delete it.",
    Busy: "Another review is being sent. Try again in a moment.",
    NotCleared: "The review is on GitHub, but your waiting comments could not be cleared here. Delete them, so they are not sent twice.",
    Local: "Something could not be read or saved on this machine. Nothing was sent.",
    Unknown: "Something went wrong while sending. Look at the pull request on GitHub before you try again.",
  };

  const lost = $derived(drafts.filter((d) => !d.placed).length);
  const says = $derived(drafts.length > 0 || summary.trim() !== "");
  const picked = $derived(CHOICES.find((c) => c.id === choice)!);
  const blocked = $derived(
    choice === "Mark" ? null : lost ? WHY.Unplaced : choice !== "Approve" && !says ? WHY.Empty : null,
  );
</script>

<Popover {anchor} label="Finish review" {onclose}>
  <form class="finish" data-testid="finish" onsubmit={(e) => { e.preventDefault(); if (!blocked && !sending) onsubmit(false); }}>
    <fieldset disabled={sending}>
      <legend class="sr">What to do</legend>
      {#each CHOICES as c (c.id)}
        {@const no = own && (c.id === "Approve" || c.id === "RequestChanges")}
        <label class="choice" class:no>
          <input type="radio" name="verdict" value={c.id} bind:group={choice} disabled={no} />
          <span><strong>{c.name}</strong><small>{no ? "Not on your own pull request." : c.what}</small></span>
        </label>
      {/each}
    </fieldset>

    {#if choice !== "Mark"}
      <label class="sum">
        <span>Summary{choice === "Approve" || drafts.length ? " (optional)" : ""}</span>
        <textarea rows="4" bind:value={summary} data-testid="summary" disabled={sending} oninput={onsummary}
          onkeydown={(e) => { if (e.key === "Enter" && (e.ctrlKey || e.metaKey) && !blocked && !sending) { e.preventDefault(); onsubmit(false); } }}></textarea>
      </label>
      {#if drafts.length}
        <div class="sum">
          <span>{drafts.length === 1 ? "1 comment" : `${drafts.length} comments`}</span>
          <ul>
            {#each drafts as d (d.id)}
              <li>
                <button type="button" class="show" onclick={() => onshow(d)}>
                  {#if !d.placed}<span class="lost" title="It has lost its place"><Icon name="warn" size={13} /></span>{/if}
                  <span class="where">{d.path.split("/").pop()} · {d.reply_to ? "Your reply" : placeName(d.anchor)}</span>
                  <span class="text">{gist(d.body)}</span>
                </button>
                <button type="button" class="del" aria-label="Delete comment: {gist(d.body).slice(0, 40)}" title="Delete" onclick={() => ondelete(d)}><Icon name="trash" size={14} /></button>
              </li>
            {/each}
          </ul>
        </div>
      {/if}
    {/if}

    {#if unchecked && choice !== "Mark"}
      <p class="hint" data-testid="finish-unchecked">{unchecked === 1 ? "1 comment from an assistant is" : `${unchecked} comments from an assistant are`} not checked and will not be sent. <button type="button" class="link" onclick={onunchecked}>Check now</button></p>
    {/if}
    {#if error}
      <p class="why" role="alert" data-testid="submit-error" data-code={error}>{WHY[error]}</p>
    {:else if blocked}
      <p class="hint" data-testid="submit-blocked">{blocked}</p>
    {/if}
    <div class="go">
      {#if choice !== "Mark" && error !== "Moved"}<span class="hint">Posts to {account} on GitHub</span>{/if}
      {#if error === "Moved"}
        <button type="button" class="btn sm" data-testid="submit-anyway" disabled={sending} onclick={() => onsubmit(true)}>Send for the version I read</button>
        <button type="button" class="btn sm primary" onclick={onreload}>Show the new commits</button>
      {:else}
        <button type="submit" class="btn sm primary" data-testid="submit" disabled={!!blocked || sending}>{sending ? "Sending…" : picked.go}</button>
      {/if}
    </div>
  </form>
</Popover>

<style>
  .finish { width: min(420px, calc(100vw - 48px)); display: flex; flex-direction: column; gap: var(--s-3); padding: var(--s-2); }
  fieldset { display: flex; flex-direction: column; margin: 0; padding: 0; border: 0; }
  .choice { display: flex; align-items: flex-start; gap: var(--s-2); padding: var(--s-1_5) var(--s-2); border-radius: var(--r-sm); cursor: pointer; }
  .choice:hover { background: var(--hover); }
  .choice:has(:checked) { background: var(--sel); }
  .choice.no { cursor: default; color: var(--muted); background: none; }
  .choice input { margin-top: 2px; }
  .choice strong { display: block; font-weight: 600; }
  small { font: var(--t-body); color: var(--muted); }
  .sum { display: flex; flex-direction: column; gap: var(--s-1); }
  .sum > span { font: var(--t-chip); color: var(--text-2); }
  textarea { width: 100%; padding: var(--s-2); border: 1px solid var(--border-2); border-radius: var(--r-sm); background: var(--surface); color: var(--text); font: var(--t-body); resize: vertical; }
  ul { max-height: 180px; overflow: auto; margin: 0; padding: 0; list-style: none; border: 1px solid var(--border); border-radius: var(--r-sm); }
  li + li { border-top: 1px solid var(--border); }
  li { display: flex; }
  .del { flex: none; padding: 0 var(--s-2); border: 0; background: none; color: var(--muted); cursor: pointer; }
  .del:hover { background: var(--hover); color: var(--fail-fg); }
  .show { flex: 1; min-width: 0; display: grid; grid-template-columns: auto minmax(0, 1fr); column-gap: var(--s-1); padding: var(--s-1_5) var(--s-2); border: 0; background: none; color: var(--text); font: var(--t-body); text-align: left; cursor: pointer; }
  .show:hover { background: var(--hover); }
  .lost { color: var(--attn-fg); }
  .where { grid-column: 2; font: var(--t-mono); color: var(--muted); }
  .text { grid-column: 2; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .why { margin: 0; padding: var(--s-2); border-radius: var(--r-sm); background: var(--attn-bg); color: var(--attn-fg); }
  .hint { margin: 0; color: var(--muted); }
  .link { padding: 0; border: 0; background: none; color: var(--needs-fg); font: inherit; text-decoration: underline; cursor: pointer; }
  .go { display: flex; flex-wrap: wrap; align-items: center; justify-content: flex-end; gap: var(--s-2); }
  .go .hint { margin-right: auto; }
  .sr { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
</style>
