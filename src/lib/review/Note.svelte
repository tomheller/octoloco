<script lang="ts">
  // One comment in the review view: mine, waiting to be submitted (U62), or a
  // thread that is on GitHub already, to answer or resolve (U65, U68).
  import type { ReviewDraft_Serialize, ReviewThread_Serialize } from "../bindings";
  import { fullTime, timeAgo } from "../inbox/detail/timeline";
  import type { Snippet } from "svelte";
  import { openExternal, type OpenUrl } from "../opener";
  import Icon from "../shell/Icon.svelte";
  import Avatar from "../ui/Avatar.svelte";
  import { actorFromLogin } from "../ui/avatar";
  import Composer from "./Composer.svelte";
  import CommentText from "./CommentText.svelte";
  import { areaOf, linesOf, placeName } from "./anchor";
  import { hasSuggestion } from "./suggest";

  let {
    draft = null,
    thread = null,
    n = null,
    target = null,
    editing = false,
    onediting,
    onedit,
    ondelete,
    onfile,
    onprivate,
    oncheck,
    onreply,
    onresolve,
    onapply,
    oneditor,
    problem = null,
    offer = null,
    done = null,
    unfold = false,
    fresh = false,
    children,
    open = openExternal,
  }: {
    draft?: ReviewDraft_Serialize | null;
    thread?: ReviewThread_Serialize | null;
    /** The number of its area on the image. */
    n?: number | null;
    /** Its lines in the new version, which a suggestion replaces (U66). */
    target?: readonly string[] | null;
    /** Which comment is being changed is the parent's: it ends all editing before sending. */
    editing?: boolean;
    onediting?: (on: boolean) => void;
    onedit?: (body: string) => Promise<boolean>;
    ondelete?: () => void;
    /** Puts a comment whose lines are gone on the file. */
    onfile?: () => void;
    /** Makes it a private note, or a comment again (U70). */
    onprivate?: (on: boolean) => void;
    /** Takes a comment an assistant staged into my review (U82). */
    oncheck?: () => void;
    onreply?: () => void;
    onresolve?: (on: boolean) => Promise<void>;
    /** Puts a comment's suggestion into my worktree (U75). */
    onapply?: (comment: string) => void;
    oneditor?: () => void;
    /** Why something about the thread did not work. */
    problem?: string | null;
    /** What would help with that. */
    offer?: { label: string; run: () => void } | null;
    /** Something of mine is under a thread: never fold that away. */
    unfold?: boolean;
    /** It had something new when it came on the screen (U81). */
    fresh?: boolean;
    /** What was just done about it. */
    done?: string | null;
    /** What waits under a thread: my answers to it. */
    children?: Snippet;
    open?: OpenUrl;
  } = $props();

  // The sync keeps the start of a comment only (db/detail.rs).
  const PREVIEW = 280;
  const long = (b: string) => [...b].length >= PREVIEW - 80;
  let busy = $state(false);
  async function resolve(on: boolean) {
    if (busy) return;
    busy = true;
    await onresolve?.(on);
    busy = false;
  }
  const url = $derived(thread?.notes[0]?.url ?? null);
</script>

{#snippet place(anchor: ReviewDraft_Serialize["anchor"])}
  {#if n !== null}<span class="pin" aria-hidden="true">{n}</span>{/if}
  <strong>{placeName(anchor)}</strong>
{/snippet}

{#if draft && editing}
  <Composer
    place={draft.reply_to ? "Your reply" : placeName(draft.anchor)}
    text={draft.body}
    target={linesOf(draft.anchor) ? target : undefined}
    onsave={async (b) => (await onedit?.(b)) ?? false}
    oncancel={() => onediting?.(false)}
  />
{:else if draft}
  <article class="note mine" data-testid="draft" data-id={draft.id} data-placed={draft.placed} data-private={draft.private} data-staged={!!draft.staged_by}>
    <div class="note-head">
      {#if draft.reply_to}<strong>Your reply</strong>{:else}{@render place(draft.anchor)}{/if}
      {#if draft.staged_by}<span class="chip ask" title="An assistant wrote this. It is not in your review until you add it.">From {draft.staged_by}, not checked</span>{:else if draft.private}<span class="chip done" title="Stays on this machine">Private note</span>{:else}<span class="chip wait"><Icon name="pend" size={11} />Not sent yet</span>{/if}
      <span class="acts">
        {#if draft.staged_by}<button type="button" class="act" data-testid="staged-add" title="It will be sent with your review" onclick={() => oncheck?.()}>Add to review</button>{/if}
        {#if !draft.reply_to}<button type="button" class="act" data-testid="toggle-private" title={draft.private ? "It will be sent with your review" : "Keeps it on this machine, never sent"} onclick={() => onprivate?.(!draft.private)}>{draft.private ? "Make it a comment" : "Keep private"}</button>{/if}
        <button type="button" class="act" onclick={() => onediting?.(true)}>Edit</button>
        <button type="button" class="act" onclick={() => ondelete?.()}>Delete</button>
      </span>
    </div>
    <div class="body"><CommentText body={draft.body} was={target} /></div>
    {#if draft.placed && !target && hasSuggestion(draft.body)}
      <div class="gone" role="status" data-testid="cannot-apply"><Icon name="warn" size={14} /><span>GitHub cannot apply this suggestion here. It works on lines of the new version only.</span></div>
    {/if}
    {#if !draft.placed}
      <div class="gone" role="status">
        <Icon name="warn" size={14} />
        <span>{draft.reply_to ? "The thread this answers is gone from GitHub." : `${areaOf(draft.anchor) ? "This image" : "What this is about"} changed since you wrote it.`}</span>
        <button type="button" class="btn sm" data-testid="draft-on-file" onclick={() => onfile?.()}>Put it on the whole file</button>
      </div>
    {/if}
  </article>
{:else if thread}
  <details class="note" data-testid="gh-thread" open={unfold || fresh || !thread.resolved}>
    <summary class="note-head">
      <span class="chev" aria-hidden="true"><Icon name="chevron" size={12} /></span>
      {@render place(thread.anchor)}
      {#if fresh}<span class="chip wait" data-testid="thread-new">New</span>{/if}
      {#if thread.resolved}<span class="chip done"><Icon name="check" size={11} />Resolved</span>{:else if thread.outdated}<span class="chip done">Outdated</span>{/if}
      <span class="acts">
        {#if onreply}<button type="button" class="act" data-testid="thread-reply" onclick={(e) => { e.preventDefault(); onreply(); }}>Reply</button>{/if}
        {#if onresolve}<button type="button" class="act" data-testid="thread-resolve" disabled={busy} title="On GitHub, at once" onclick={(e) => { e.preventDefault(); void resolve(!thread.resolved); }}>{thread.resolved ? "Reopen" : "Resolve"}</button>{/if}
        {#if oneditor}<button type="button" class="act" data-testid="thread-editor" title="Opens the file in your worktree, at this line" onclick={(e) => { e.preventDefault(); oneditor(); }}>Open in editor</button>{/if}
        {#if url}<button type="button" class="act" title={url} aria-label="Open on GitHub" onclick={(e) => { e.preventDefault(); void open(url); }}><Icon name="open" size={12} /></button>{/if}
      </span>
    </summary>
    {#each thread.notes as c, i (i)}
      <div class="said">
        <Avatar actor={actorFromLogin(c.author)} size={20} />
        <div>
          <span class="who">{c.author ?? "unknown"}</span>
          <time datetime={c.at} title={fullTime(c.at)}>{timeAgo(c.at, Date.now())}</time>
          <div class="body"><CommentText body={c.body} was={thread.outdated ? null : target} cut={!c.whole && long(c.body)} /></div>
          {#if c.apply && onapply}<button type="button" class="btn sm apply" data-testid="apply" title="Changes the file in your worktree. You commit and push it." onclick={() => onapply(c.apply!)}>Apply to my worktree</button>{/if}
        </div>
      </div>
    {/each}
    {@render children?.()}
    {#if problem}<div class="gone" role="alert"><Icon name="warn" size={14} /><span>{problem}</span>{#if offer}<button type="button" class="btn sm" data-testid="offer" onclick={offer.run}>{offer.label}</button>{/if}</div>{/if}
    {#if done}<div class="did" role="status"><Icon name="check" size={14} /><span>{done}</span></div>{/if}
  </details>
{/if}

<style>
  summary { cursor: pointer; list-style: none; }
  summary::-webkit-details-marker { display: none; }
  .chev { display: inline-flex; color: var(--muted); }
  details[open] .chev { transform: rotate(90deg); }
  .said { display: grid; grid-template-columns: 20px minmax(0, 1fr); gap: var(--s-2); }
  .who { font-weight: 600; }
  time { margin-left: var(--s-1); color: var(--muted); font: var(--t-mono); }
  .apply { margin-top: var(--s-2); }
  .did { display: flex; align-items: center; gap: var(--s-2); color: var(--ok-fg); }
  .gone { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s-2); color: var(--attn-fg); }
</style>
