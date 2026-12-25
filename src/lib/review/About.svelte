<script lang="ts">
  // What the PR is for (U79): its description, then what people wrote about
  // it as a whole, to read before the code.
  import type { Talk } from "../bindings";
  import Markdown from "../ui/Markdown.svelte";
  import { isBlank } from "../ui/markdown";
  import Conversation from "./Conversation.svelte";

  let { title, body, talk, prId, oncomment, onseen }: {
    title: string;
    body: string | null;
    talk: Talk;
    prId: string;
    oncomment: (body: string) => Promise<string | null>;
    onseen: (at: string) => void;
  } = $props();
</script>

<article data-testid="about">
  <h3>{title}</h3>
  {#if body !== null && !isBlank(body)}<Markdown text={body} />
  {:else}<p class="none">{body === null ? "The description appears here after the next sync." : "No description."}</p>{/if}
  <h4>Conversation</h4>
  <Conversation {talk} {prId} {oncomment} {onseen} />
</article>

<style>
  article { max-width: 760px; padding: var(--s-5) var(--s-6) var(--s-7); }
  h3 { margin: 0 0 var(--s-3); font: var(--t-title); overflow-wrap: anywhere; }
  h4 { margin: var(--s-6) 0 var(--s-3); padding-top: var(--s-4); border-top: 1px solid var(--border); font: var(--t-heading); }
  .none { margin: 0; color: var(--muted); font: var(--t-body); }
</style>
