<script lang="ts">
  // Inbox screen (U1, U3, U6; #73). Presentation plus keyboard wiring only:
  //   - what is shown comes from `inbox` (screen.ts state) through
  //     inboxViewModel (sections, tally counts, reason chips, headline) and
  //     inboxItems (the flat list VirtualList windows);
  //   - row meta (age, CI, review decision, diff) comes from rowMeta.ts;
  //   - errors are shown by code through inboxErrorMessage, never raw text,
  //     over the last good data the store kept.
  //
  // Keyboard: the central keymap (passed in, attached to window by the app)
  // owns j / k / Enter. j and k move focus across sections with the list's
  // moveFocusBy (headers are not focusable, so they are skipped) and the
  // selection follows the focused row's PR id. Enter is list.open: the list
  // runs with keymapEnter, so it leaves Enter to the keymap, and list.open
  // calls selectFocused(), whose onselect opens the detail slot: one press,
  // one open. Selection is a PR id and focus a row key, so both survive a
  // refresh of the same PRs, and a pinned PR shown in two sections is
  // selected in both.
  import Icon from "../shell/Icon.svelte";
  import { inboxWithoutMuted } from "../workspaces/Mute.svelte";
  import type { Api } from "../api";
  import type { Bucket, InboxRow } from "../bindings";
  import type { Keymap } from "../keyboard/keymap";
  import type { InboxBucketView } from "../shell/view";
  import FilterChips from "./FilterChips.svelte";
  import type { SearchChips } from "../stores/chips";
  import type { QueryStore } from "../stores/query";
  import InboxDetail from "./InboxDetail.svelte";
  import ReviewSession from "./ReviewSession.svelte";
  import VirtualList from "./VirtualList.svelte";
  import { ciGlyph, diffParts, formatAge, newEventsLabel, reviewGlyph } from "./rowMeta";
  import { inboxErrorMessage, type InboxScreenState } from "./screen";
  import { inboxViewModel } from "./viewModel";
  import { inboxItems, sectionKey, type InboxItem, type VirtualItem } from "./virtual";

  type EmptyItem = VirtualItem & { kind: "empty"; focusable: false; title: string; body: string };
  type Item = InboxItem | EmptyItem;

  const ROW_H = 52;
  const HEADER_H = 34;
  const EMPTY_H = 104;
  const FALLBACK_VIEWPORT = 600;

  let {
    inbox,
    bucketView = null,
    keymap = null,
    search = null,
    queryStore = null,
    now,
    viewportHeight = null,
    onopen = () => {},
    loadDetail,
    loadNote,
    saveNote,
    loadChecklist,
    saveChecklist,
    actionsApi,
    refreshInbox = async () => {},
    muted = [],
    online = typeof navigator === "undefined" ? true : navigator.onLine !== false,
    rateLimited = false,
  }: {
    inbox: InboxScreenState;
    /** Repos muted in the active workspace; their rows are left out of the list. */
    muted?: string[];
    /** False while the machine is offline; a load error then reads as an offline sentence. */
    online?: boolean;
    /** True when GitHub is rate-limiting; a load error then reads as a rate-limit sentence. */
    rateLimited?: boolean;
    /** A single sidebar bucket, or null for the full multi-section inbox. */
    bucketView?: InboxBucketView | null;
    /** The app's central keymap; null leaves the list mouse/arrow-only. */
    keymap?: Keymap | null;
    /** U26: the search/filter-chip store; its pills render above the list. */
    search?: SearchChips | null;
    queryStore?: QueryStore | null;
    /** Clock for row ages (ms since epoch). */
    now: number;
    /** Fixed list height; null measures the container. */
    viewportHeight?: number | null;
    /** Called once each time the detail slot opens a PR. */
    onopen?: (id: string) => void;
    /** get_pr_detail for the detail pane; the pane's default when absent. */
    loadDetail?: Api["getPrDetail"];
    loadNote?: Api["getPrNote"];
    saveNote?: Api["setPrNote"];
    loadChecklist?: Api["getPrChecklist"];
    saveChecklist?: Api["setPrChecklist"];
    actionsApi?: Pick<Api, "markDone" | "snooze" | "pin" | "unpin" | "undo"> & Partial<Pick<Api, "setPrReminder" | "clearPrReminder" | "getPrReminder">>;
    refreshInbox?: () => Promise<void>;
  } = $props();

  /** Sections the user expanded or collapsed, over the view model's default. */
  let toggled = $state<Partial<Record<Bucket, boolean>>>({});
  let focusedKey = $state<string | null>(null);
  let selectedId = $state<string | null>(null);
  let openedId = $state<string | null>(null);
  let openedSnapshot = $state<InboxRow | null>(null);
  /** The focused review session replaces the list while true (U21). */
  let reviewing = $state(false);
  let measured = $state(0);
  let listEl: HTMLElement | undefined = $state();
  let list: { moveFocusBy(delta: number): void; selectFocused(): void } | undefined = $state();

  const vm = $derived(
    inbox.data
      ? inboxViewModel({
          tally: inbox.data.tally,
          rows: Object.fromEntries(
            Object.entries(inbox.data.rows).map(([b, rs]) => [b, inboxWithoutMuted(rs, muted, (r) => r.repo_full_name)]),
          ) as typeof inbox.data.rows,
        })
      : null,
  );
  const title = $derived(bucketView ?? "Inbox");
  const sections = $derived(
    vm
      ? vm.sections
          .filter((s) => bucketView === null || s.bucket === bucketView)
          .map((s) => ({
            ...s,
            collapsed: bucketView === s.bucket ? (toggled[s.bucket] ?? false) : (toggled[s.bucket] ?? s.collapsed),
          }))
      : [],
  );
  const collapsed = $derived(new Map(sections.map((s) => [s.bucket, s.collapsed])));
  const items = $derived.by((): Item[] => {
    if (!vm) return [];
    const out: Item[] = inboxItems(sections, { row: ROW_H, header: HEADER_H });
    if (!bucketView && vm.headline.kind === "inbox-zero" && !collapsed.get("NeedsMe")) {
      const at = out.findIndex((i) => i.key === sectionKey("NeedsMe"));
      const empty: EmptyItem = {
        kind: "empty",
        key: "empty:NeedsMe",
        height: EMPTY_H,
        focusable: false,
        title: vm.headline.title,
        body: vm.headline.body,
      };
      out.splice(at + 1, 0, empty);
    }
    return out;
  });
  const rowByKey = $derived(
    new Map(items.flatMap((i) => (i.kind === "row" ? [[i.key, i.view.row] as const] : []))),
  );
  /** The open PR as the latest data shows it; the snapshot if it left the lists. */
  const openedRow = $derived.by(() => {
    if (openedId === null) return null;
    for (const r of rowByKey.values()) if (r.node_id === openedId) return r;
    return openedSnapshot;
  });
  /** Needs-me rows the screen already loaded; the only input to a session. */
  const needsMe = $derived(inbox.data?.rows.NeedsMe ?? []);
  /** U41: a load error as plain sentences; the code stays in data-code only. */
  const error = $derived.by(() => {
    if (inbox.status !== "error") return null;
    const m = inboxErrorMessage(inbox.error);
    if (m.code === "MissingMe" || m.code === "Database") return m;
    if (!online) {
      return { ...m, title: "You're offline", body: "The inbox can't refresh without a connection. It will try again when you're back online." };
    }
    if (rateLimited) {
      return { ...m, title: "GitHub is rate limiting", body: "GitHub asked for a pause. The inbox will try again on the next sync." };
    }
    return m;
  });
  const vh = $derived(viewportHeight ?? (measured > 0 ? measured : FALLBACK_VIEWPORT));

  function onfocuschange(key: string | null) {
    const r = key === null ? undefined : rowByKey.get(key);
    if (r) selectedId = r.node_id;
  }

  function onselect(id: string, key: string) {
    selectedId = id;
    openedId = id;
    openedSnapshot = rowByKey.get(key) ?? null;
    onopen(id);
  }

  /**
   * Opens a PR by node id in the detail pane and selects its row, as a row
   * select does (the command palette's Enter, U30). False when the PR is in no
   * loaded bucket.
   */
  export function openPr(id: string): boolean {
    const all = Object.values(inbox.data?.rows ?? {}).flat();
    const r = [...rowByKey.values()].find((n) => n.node_id === id) ?? all.find((n) => n.node_id === id);
    if (!r) return false;
    selectedId = id;
    openedId = id;
    openedSnapshot = r;
    onopen(id);
    return true;
  }

  /** The PR the list's focus is on (selection follows focus), for row keys; undefined when none. */
  export function focusedPr(): InboxRow | undefined {
    if (selectedId === null) return undefined;
    return Object.values(inbox.data?.rows ?? {}).flat().find((n) => n.node_id === selectedId);
  }

  /** A session landing on a PR opens it in the detail pane like a row select. */
  function onsessionselect(id: string) {
    const r = needsMe.find((n) => n.node_id === id);
    if (!r) return;
    selectedId = id;
    openedId = id;
    openedSnapshot = r;
    onopen(id);
  }

  function toggle(bucket: Bucket) {
    toggled = { ...toggled, [bucket]: !collapsed.get(bucket) };
  }

  // Measure the list's height; jsdom (no layout, no ResizeObserver) keeps the fallback.
  $effect(() => {
    const el = listEl;
    if (!el) return;
    const read = () => (measured = el.clientHeight);
    read();
    if (typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(read);
    ro.observe(el);
    return () => ro.disconnect();
  });

  $effect(() => {
    const km = keymap;
    if (!km) return;
    const off = [
      km.register("list.next", () => list?.moveFocusBy(1)),
      km.register("list.prev", () => list?.moveFocusBy(-1)),
      km.register("list.open", () => list?.selectFocused()),
    ];
    return () => off.forEach((f) => f());
  });
</script>

<div class="inbox">
  <section class="pane" aria-labelledby="inbox-h">
    <div class="head">
      <h1 id="inbox-h">{title}</h1>
      {#if vm && !bucketView}
        {#if vm.headline.kind === "left"}
          <p class="headline" data-testid="inbox-headline" data-kind="left">
            <span class="count">{vm.headline.count}</span> left
          </p>
        {:else}
          <p class="headline zero" data-testid="inbox-headline" data-kind="inbox-zero">{vm.headline.title}</p>
        {/if}
        {#if needsMe.length > 0 && !reviewing}
          <button type="button" class="review-btn" onclick={() => (reviewing = true)}>Review session</button>
        {/if}
      {/if}
    </div>

    {#if search && queryStore}
      <FilterChips {search} store={queryStore} />
    {/if}

    {#if error}
      <div class="banner" role="alert" data-testid="inbox-error" data-code={error.code}>
        <Icon name="warn" size={16} />
        <span>
          <strong>{error.title}</strong>
          <span class="body">{error.body}</span>
        </span>
      </div>
    {/if}

    {#if inbox.status === "loading" && !inbox.data}
      <p class="loading" role="status" data-testid="inbox-loading">Loading your inbox…</p>
    {:else if vm && reviewing && !bucketView}
      <div class="session">
        <ReviewSession rows={needsMe} onselect={onsessionselect} />
        <button type="button" class="close-btn" onclick={() => (reviewing = false)}>Close</button>
      </div>
    {:else if vm}
      <div class="list" bind:this={listEl}>
        <VirtualList
          bind:this={list}
          bind:focusedKey
          {items}
          viewportHeight={vh}
          label={title}
          idPrefix="inbox"
          {selectedId}
          keymapEnter={keymap !== null}
          {onfocuschange}
          {onselect}
          row={rowView}
        />
      </div>
    {/if}
  </section>

  <InboxDetail
    row={openedRow}
    load={loadDetail}
    {loadNote}
    {saveNote}
    {loadChecklist}
    {saveChecklist}
    {actionsApi}
    {refreshInbox}
    {now}
    siblings={reviewing ? [] : [...rowByKey.values()]}
    onselectpr={openPr}
  />
</div>

{#snippet rowView(item: Item, _st: { focused: boolean; selected: boolean })}
  {#if item.kind === "header"}
    {@const isCollapsed = collapsed.get(item.bucket) ?? false}
    <div class="sec" data-testid="section-header" data-section={item.bucket}>
      <button type="button" class="toggle" aria-expanded={!isCollapsed} onclick={() => toggle(item.bucket)}>
        <span class="chev" class:open={!isCollapsed}><Icon name="chevron" size={12} /></span>
        <span class="sec-title">{item.title}</span>
        <span class="sec-count" data-testid="section-count">{item.count}</span>
      </button>
    </div>
  {:else if item.kind === "empty"}
    <div class="zero-state" data-testid="inbox-zero">
      <span class="rings"><Icon name="check" size={18} /></span>
      <span>
        <strong>{item.title}</strong>
        <span class="body">{item.body}</span>
      </span>
    </div>
  {:else}
    {@const r = item.view.row}
    {@const chip = item.view.chip}
    {@const ci = ciGlyph(r.ci_state)}
    {@const rv = reviewGlyph(r.review_decision)}
    {@const diff = diffParts(r.additions, r.deletions)}
    {@const fresh = newEventsLabel(r.new_events_since_viewed)}
    <div class="row" data-testid="inbox-row" data-bucket={item.bucket} data-id={r.node_id}>
      <span
        class="chip"
        data-testid="reason-chip"
        data-reason={chip.code}
        data-icon={chip.icon}
        title={chip.explanation}
        style:background="var({chip.bgToken})"
        style:color="var({chip.fgToken})"
      >
        <Icon name={chip.icon} size={13} />
        <span>{chip.label}</span>
      </span>
      <span class="main">
        <span class="title" data-testid="row-title">{r.title}</span>
        {#if r.head_sha && r.last_viewed_sha && r.head_sha !== r.last_viewed_sha}
          <span class="activity-marker" data-testid="new-activity-marker">back: new activity</span>
        {/if}
        {#if item.bucket === "NeedsMe"}
          <span class="why" data-testid="reason-explanation">{chip.explanation}</span>
        {/if}
        <span class="sub">
          <span data-testid="row-ref">{r.repo_full_name}#{r.number}</span>
          ·
          <span data-testid="row-author">{r.author_login ?? "unknown"}</span>
        </span>
      </span>
      <span class="meta">
        <span class="glyph tone-{ci.tone}" data-testid="row-ci" data-state={ci.state} title={ci.label}>
          <Icon name={ci.icon} size={14} /><span class="sr">{ci.label}</span>
        </span>
        {#if rv}
          <span class="glyph tone-{rv.tone}" data-testid="row-review" data-state={rv.state} title={rv.label}>
            <Icon name={rv.icon} size={14} /><span class="sr">{rv.label}</span>
          </span>
        {/if}
        {#if fresh}<span class="fresh" data-testid="row-new-events">{fresh}</span>{/if}
        {#if diff.add !== null}<span class="add" data-testid="row-add">{diff.add}</span>{/if}
        {#if diff.del !== null}<span class="del" data-testid="row-del">{diff.del}</span>{/if}
        <time datetime={r.remote_updated_at} data-testid="row-age">{formatAge(r.remote_updated_at, now)}</time>
      </span>
    </div>
  {/if}
{/snippet}

<style>
  .fresh { font: var(--t-label); font-weight: 600; color: var(--text); }
  .inbox {
    height: 100%;
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(280px, 38%);
  }
  .pane {
    min-width: 0;
    display: flex;
    flex-direction: column;
    padding: 22px var(--s-7) 0;
    gap: var(--s-3);
  }
  .head {
    display: flex;
    align-items: baseline;
    gap: var(--s-4);
  }
  h1 {
    margin: 0;
    font: var(--t-title);
    color: var(--text);
  }
  .headline {
    margin: 0;
    font: var(--t-heading);
    color: var(--muted);
  }
  .headline .count {
    font: var(--t-count);
    letter-spacing: -0.03em;
    color: var(--text);
  }
  .review-btn,
  .close-btn {
    margin-left: auto;
    padding: var(--s-1) var(--s-3);
    border: 1px solid var(--border-2);
    border-radius: var(--r-sm);
    background: none;
    font: var(--t-label);
    color: var(--text);
    cursor: pointer;
  }
  .close-btn {
    margin: var(--s-3) 0 0;
  }
  .session {
    flex: 1 1 auto;
    min-height: 0;
    overflow: auto;
  }
  .banner {
    display: flex;
    gap: var(--s-2);
    align-items: flex-start;
    padding: var(--s-3) var(--s-4);
    border-radius: var(--r-lg);
    background: var(--attn-bg);
    color: var(--attn-fg);
  }
  .banner .body,
  .zero-state .body {
    display: block;
    font: var(--t-body);
  }
  .loading {
    margin: 0;
    color: var(--muted);
  }
  .list {
    flex: 1 1 auto;
    min-height: 0;
  }
  .sec {
    height: 100%;
    display: flex;
    align-items: flex-end;
  }
  .toggle {
    display: flex;
    align-items: center;
    gap: var(--s-1_5);
    padding: var(--s-1) var(--s-1);
    border: 0;
    background: none;
    font: var(--t-label);
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--muted);
    cursor: pointer;
  }
  .chev {
    display: inline-flex;
    transition: transform var(--dur-fast) var(--ease-out);
  }
  .chev.open {
    transform: rotate(90deg);
  }
  .sec-count {
    font: var(--t-mono);
  }
  .zero-state {
    height: 100%;
    display: flex;
    align-items: center;
    gap: var(--s-3);
    padding: 0 var(--s-4);
    color: var(--text-2);
  }
  .rings {
    display: inline-flex;
    padding: var(--s-2);
    border: 1px solid var(--border-2);
    border-radius: var(--r-pill);
    box-shadow: 0 0 0 var(--s-1) var(--bg), 0 0 0 calc(var(--s-1) + 1px) var(--border);
    color: var(--ok-fg);
  }
  .row {
    height: 100%;
    display: grid;
    grid-template-columns: 172px minmax(0, 1fr) auto;
    align-items: center;
    gap: var(--s-3);
    padding: 0 var(--s-3);
  }
  .row:hover {
    background: var(--hover);
  }
  .chip {
    justify-self: start;
    display: inline-flex;
    align-items: center;
    gap: var(--s-1);
    padding: var(--s-1) var(--s-2);
    border-radius: var(--r-sm);
    font: var(--t-chip);
    white-space: nowrap;
  }
  .main {
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .title {
    font: var(--t-row);
    color: var(--text);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .activity-marker {
    align-self: flex-start;
    color: var(--attn-fg);
    font: var(--t-chip);
  }
  .why {
    font: var(--t-chip);
    color: var(--muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .sub {
    font: var(--t-mono);
    color: var(--muted);
  }
  .meta {
    display: flex;
    align-items: center;
    gap: var(--s-2);
    font: var(--t-mono);
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  .glyph {
    display: inline-flex;
  }
  .tone-ok { color: var(--ok-fg); }
  .tone-fail { color: var(--fail-fg); }
  .tone-wait { color: var(--wait-fg); }
  .tone-attn { color: var(--attn-fg); }
  .tone-neutral { color: var(--muted); }
  .add { color: var(--ok-fg); }
  .del { color: var(--fail-fg); }
  /* U40: usable down to a 900 px window. Below 1000 px the row sheds its widest
     parts (the diff size, a long chip label) so the list never scrolls sideways
     and the detail column keeps its width. */
  @media (max-width: 1000px) {
    .inbox {
      grid-template-columns: minmax(0, 1fr) minmax(260px, 34%);
    }
    .pane {
      padding: 22px var(--s-4) 0;
      overflow-x: hidden;
    }
    .row {
      grid-template-columns: 112px minmax(0, 1fr) auto;
      gap: var(--s-2);
    }
    .chip {
      max-width: 112px;
      overflow: hidden;
    }
    .chip span {
      overflow: hidden;
      text-overflow: ellipsis;
    }
    .add,
    .del {
      display: none;
    }
  }
  .sr {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
