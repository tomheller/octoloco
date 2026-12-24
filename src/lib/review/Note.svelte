<script lang="ts">
  // One comment in the review view: mine, waiting to be submitted (U62), or a
  // thread that is on GitHub already, read-only (U65).
  import type { ReviewDraft, ReviewThread_Serialize } from "../bindings";
  import { fullTime, timeAgo } from "../inbox/detail/timeline";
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
    open = openExternal,
  }: {
    draft?: ReviewDraft | null;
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
    open?: OpenUrl;
  } = $props();

  // The sync keeps the start of a comment only (db/detail.rs).
  const PREVIEW = 280;
  const long = (b: string) => [...b].length >= PREVIEW - 80;
  const url = $derived(thread?.notes[0]?.url ?? null);
</script>

{#snippet place(anchor: ReviewDraft["anchor"])}
  {#if n !== null}<span class="pin" aria-hidden="true">{n}</span>{/if}
  <strong>{placeName(anchor)}</strong>
{/snippet}

{#if draft && editing}
  <Composer
    place={placeName(draft.anchor)}
    text={draft.body}
    target={linesOf(draft.anchor) ? target : undefined}
    onsave={async (b) => (await onedit?.(b)) ?? false}
    oncancel={() => onediting?.(false)}
  />
{:else if draft}
  <article class="note mine" data-testid="draft" data-id={draft.id} data-placed={draft.placed}>
    <div class="note-head">
      {@render place(draft.anchor)}
      <span class="chip wait"><Icon name="pend" size={11} />Not sent yet</span>
      <span class="acts">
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
        <span>{areaOf(draft.anchor) ? "This image" : "What this is about"} changed since you wrote it.</span>
        <button type="button" class="btn sm" data-testid="draft-on-file" onclick={() => onfile?.()}>Put it on the whole file</button>
      </div>
    {/if}
  </article>
{:else if thread}
  <details class="note" data-testid="gh-thread" open={!thread.resolved}>
    <summary class="note-head">
      <span class="chev" aria-hidden="true"><Icon name="chevron" size={12} /></span>
      {@render place(thread.anchor)}
      {#if thread.resolved}<span class="chip done"><Icon name="check" size={11} />Resolved</span>{:else if thread.outdated}<span class="chip done">Outdated</span>{/if}
      <span class="acts">
        {#if url}<button type="button" class="act" title={url} onclick={(e) => { e.preventDefault(); void open(url); }}>Answer on GitHub<Icon name="open" size={12} /></button>{/if}
      </span>
    </summary>
    {#each thread.notes as c, i (i)}
      <div class="said">
        <Avatar actor={actorFromLogin(c.author)} size={20} />
        <div>
          <span class="who">{c.author ?? "unknown"}</span>
          <time datetime={c.at} title={fullTime(c.at)}>{timeAgo(c.at, Date.now())}</time>
          <div class="body"><CommentText body={c.body} was={thread.outdated ? null : target} cut={long(c.body)} /></div>
        </div>
      </div>
    {/each}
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
  .gone { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s-2); color: var(--attn-fg); }
</style>
