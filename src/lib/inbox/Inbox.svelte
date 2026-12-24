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
  import Avatar from "../ui/Avatar.svelte";
  import Kbd from "../ui/Kbd.svelte";
  import { actorFromLogin } from "../ui/avatar";
  import { openExternal } from "../opener";
  import UndoToast from "./UndoToast.svelte";
  import SnoozePopover from "./SnoozePopover.svelte";
  import { lastSnooze, type SnoozeId } from "./snooze";
  import { QUICK_SCOPES, REASONS, progressSegments, reasonChip, sameCodes, scopeCodes, type ReasonCode } from "./viewModel";
  import type { UndoToken_Serialize } from "../bindings";
  import { inboxWithoutMuted } from "../workspaces/Mute.svelte";
  import type { Api } from "../api";
  import type { Bucket, InboxRow } from "../bindings";
  import type { Keymap } from "../keyboard/keymap";
  import type { InboxBucketView } from "../shell/view";
  import FilterChips from "./FilterChips.svelte";
  import type { SearchChips } from "../stores/chips";
  import { emptyWords, type EmptyAction, type EmptyWords, type SetupGap } from "./emptyWords";
  import { chips, emptyFilters, matchesFilters, type QueryStore } from "../stores/query";
  import type { AccountInfo } from "../bindings";
  import InboxDetail from "./InboxDetail.svelte";
  import ReviewSession from "./ReviewSession.svelte";
  import type { SessionState } from "./sessionState";
  import VirtualList from "./VirtualList.svelte";
  import { ciGlyph, diffParts, estLabel, formatAge, newEventsLabel, reviewGlyph } from "./rowMeta";
  import { inboxErrorMessage, type InboxScreenState } from "./screen";
  import { inboxHeadline, inboxViewModel } from "./viewModel";
  import { inboxItems, sectionKey, type InboxItem, type VirtualItem } from "./virtual";

  type EmptyItem = VirtualItem & { kind: "empty"; focusable: false; title: string; body: string; words: EmptyWords | null };
  type Item = InboxItem | EmptyItem;

  // The list column's width while a PR is open; dragged from the divider and kept.
  const WIDTH_KEY = "octoloco.listWidth";
  const MIN_W = 300;
  const MAX_W = 720;
  const clampW = (w: number) => Math.round(Math.min(MAX_W, Math.max(MIN_W, w)));
  function loadWidth(): number {
    try {
      const v = Number(localStorage.getItem(WIDTH_KEY));
      return Number.isFinite(v) && v > 0 ? clampW(v) : 400;
    } catch {
      return 400;
    }
  }
  let listW = $state(loadWidth());
  let dragging = $state(false);
  function saveWidth() {
    try {
      localStorage.setItem(WIDTH_KEY, String(listW));
    } catch {
      // storage blocked: the width still applies this session
    }
  }
  function startDrag(e: PointerEvent) {
    const el = e.currentTarget as HTMLElement;
    const left = (el.parentElement as HTMLElement).getBoundingClientRect().left;
    // No text selection while dragging, anywhere on the page.
    e.preventDefault();
    const prevSelect = document.body.style.userSelect;
    document.body.style.userSelect = "none";
    dragging = true;
    el.setPointerCapture(e.pointerId);
    const move = (ev: PointerEvent) => (listW = clampW(ev.clientX - left));
    const up = () => {
      dragging = false;
      document.body.style.userSelect = prevSelect;
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      el.removeEventListener("pointercancel", up);
      saveWidth();
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
    el.addEventListener("pointercancel", up);
  }
  function gripKey(e: KeyboardEvent) {
    const step = e.shiftKey ? 64 : 16;
    if (e.key === "ArrowLeft") listW = clampW(listW - step);
    else if (e.key === "ArrowRight") listW = clampW(listW + step);
    else if (e.key === "Home") listW = 400;
    else return;
    e.preventDefault();
    saveWidth();
  }

  const KEY_HINTS: [string, string][] = [["j k", "move"], ["↵", "open"], ["e", "done"], ["s", "snooze"], ["p", "pin"], ["o", "browser"], ["w", "worktree"], ["⌘K", "commands"], ["?", "help"]];
  const ROW_H = 60;
  const HEADER_H = 34;
  const EMPTY_H = 280;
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
    onworktree = () => {},
    onreview = null,
    onsession,
    ongowaiting = () => {},
    onclose = () => {},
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
    accounts = [],
    setup = null,
    onsetup = () => {},
  }: {
    inbox: InboxScreenState;
    /** Why there can be no PRs yet; the empty list then says what to set up. */
    setup?: SetupGap | null;
    /** The empty list's button for `setup` was pressed. */
    onsetup?: (action: Exclude<EmptyAction, "clear-filters">) => void;
    /** Repos muted in the active workspace; their rows are left out of the list. */
    muted?: string[];
    /** False while the machine is offline; a load error then reads as an offline sentence. */
    online?: boolean;
    /** The gh accounts with their orgs; rows show an account marker when two or more are signed in. */
    accounts?: AccountInfo[];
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
    /** The row's Worktree action (w): the app starts the open-in-worktree flow for the selected PR. */
    onworktree?: (row: InboxRow) => void;
    /** Opens the review view for the selected PR (U58). */
    onreview?: ((row: InboxRow) => void) | null;
    /** What the running review session is on (U67); null when none runs. */
    onsession?: (s: SessionState | null) => void;
    /** The inbox-zero "waiting on others" link (g w). */
    ongowaiting?: () => void;
    /** Called when Esc closes the open detail pane. */
    onclose?: () => void;
    /** Called once each time the detail slot opens a PR. */
    onopen?: (id: string) => void;
    /** get_pr_detail for the detail pane; the pane's default when absent. */
    loadDetail?: Api["getPrDetail"];
    loadNote?: Api["getPrNote"];
    saveNote?: Api["setPrNote"];
    loadChecklist?: Api["getPrChecklist"];
    saveChecklist?: Api["setPrChecklist"];
    actionsApi?: Pick<Api, "markDone" | "snooze" | "unsnooze" | "pin" | "unpin" | "undo"> & Partial<Pick<Api, "setPrReminder" | "clearPrReminder" | "getPrReminder" | "listRepos" | "planReviewSession" | "recordReviewSession" | "sendReply" | "resolveThread" | "refresh">>;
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
  let session = $state<ReturnType<typeof ReviewSession> | null>(null);
  /** The session's Done button: the same Done as the row key. */
  async function doneFromSession(id: string): Promise<boolean> {
    const r = needsMe.find((n) => n.node_id === id);
    return r ? (await act("done", r)) === true : false;
  }
  let measured = $state(0);
  let listEl: HTMLElement | undefined = $state();
  let list: { moveFocusBy(delta: number): void; selectFocused(): void } | undefined = $state();

  /** Reason chips switched on above the list; empty shows every Needs-me row. */
  let reasonOn = $state<string[]>([]);
  const reasonCounts = $derived.by(() => {
    const m = new Map<string, number>();
    for (const r of kept?.NeedsMe ?? []) m.set(r.reason, (m.get(r.reason) ?? 0) + 1);
    return [...m].map(([code, n]) => ({ code, n, spec: REASONS[code as ReasonCode] })).filter((c) => c.spec);
  });
  /** Switched-on reasons that still have a chip: a reason whose last row left cannot keep hiding the list. */
  const reasonActive = $derived(reasonOn.filter((c) => reasonCounts.some((rc) => rc.code === c)));
  function toggleReason(code: string) {
    reasonOn = reasonActive.includes(code) ? reasonActive.filter((c) => c !== code) : [...reasonActive, code];
  }
  const presentReasons = $derived(new Set(reasonCounts.map((c) => c.code)));
  /** A quick pill sets the reason filters to its codes; clicking the lit one, or All, clears them. */
  function pickScope(codes: string[]) {
    reasonOn = sameCodes(reasonActive, codes) ? [] : codes;
  }
  const needsFilter = (rows: InboxRow[]) => (reasonActive.length === 0 ? rows : rows.filter((r) => reasonActive.includes(r.reason)));

  let toast = $state<{ id: number; message: string; token: UndoToken_Serialize } | null>(null);
  let toastSeq = 0;
  type RowAction = "done" | "snooze" | "pin" | "open" | "worktree";
  /** The snooze picker, open over a row. */
  let snoozing = $state<{ row: InboxRow; anchor: HTMLElement | undefined } | null>(null);
  function openSnooze(r: InboxRow) {
    const rowEl = [...document.querySelectorAll<HTMLElement>('[data-testid="inbox-row"]')].find((e) => e.dataset.id === r.node_id);
    snoozing = { row: r, anchor: rowEl?.querySelector<HTMLElement>('[aria-label="Snooze"]') ?? rowEl };
  }
  async function snoozeTo(r: InboxRow, until: string, id: SnoozeId) {
    snoozing = null;
    if (id !== "custom") {
      try {
        localStorage.setItem("octoloco.snooze.last", id);
      } catch {
        // storage unavailable: Enter repeats tomorrow
      }
    }
    await act("snooze", r, until);
  }
  async function act(kind: RowAction, r: InboxRow, until?: string) {
    if (kind === "open") {
      void openExternal(r.url);
      return;
    }
    if (kind === "worktree") {
      selectedId = r.node_id;
      onworktree(r);
      return;
    }
    if (kind === "snooze" && until === undefined) {
      openSnooze(r);
      return;
    }
    if (!actionsApi) return;
    const ref = `${r.repo_full_name}#${r.number}`;
    const res =
      kind === "done"
        ? await actionsApi.markDone(r.node_id)
        : kind === "pin"
          ? await (r.pinned ? actionsApi.unpin(r.node_id) : actionsApi.pin(r.node_id))
          : await actionsApi.snooze(r.node_id, until!);
    if (!("ok" in res)) return false;
    // A review session moves on when the PR it is on is dealt with here.
    if (kind === "done" || kind === "snooze") session?.handled(r.node_id, kind === "done" ? "done" : "skipped");
    const message =
      kind === "done" ? `Done · ${ref} — comes back on new activity`
      : kind === "pin" ? `${r.pinned ? "Unpinned" : "Pinned"} · ${ref}`
      : `Snoozed · ${ref} — back ${new Date(until!).toLocaleString([], { weekday: "short", hour: "2-digit", minute: "2-digit" })}`;
    toast = { id: ++toastSeq, message, token: res.ok };
    await refreshInbox();
    return true;
  }
  const selectedRow = () => (selectedId === null ? undefined : focusedPr());

  const accountMap = $derived(new Map(accounts.flatMap((a) => a.orgs.map((o) => [o.toLowerCase(), a.login] as const))));
  const accountOf = (org: string) => accountMap.get(org.toLowerCase()) ?? null;
  const signedIn = $derived(accounts.filter((a) => a.signed_in).map((a) => a.login));
  const multiAccount = $derived(signedIn.length > 1);
  /** The search filters in force; rows that fail them are left out. */
  let qf = $state(emptyFilters());
  $effect(() => {
    if (!queryStore) return;
    qf = queryStore.get().filters;
    return queryStore.subscribe((st) => (qf = st.filters));
  });
  const filtering = $derived(chips(qf).length > 0 || qf.text !== "");

  /** The rows in force per bucket: muted repos and what the search leaves out are gone. */
  const kept = $derived.by(() => {
    if (!inbox.data) return null;
    return Object.fromEntries(
      Object.entries(inbox.data.rows).map(([b, rs]) => [
        b,
        inboxWithoutMuted(rs, muted, (r) => r.repo_full_name).filter((r) => !filtering || matchesFilters(r, qf, accountOf, now)),
      ]),
    ) as typeof inbox.data.rows;
  });
  function emptyAction(id: EmptyAction) {
    if (id === "clear-filters") queryStore?.clear();
    else onsetup(id);
  }
  const vm = $derived(
    inbox.data && kept
      ? inboxViewModel({
          // The stored tally counts every PR; while a search or org filter is on, count what it leaves.
          tally: filtering
            ? { needs_me: kept.NeedsMe?.length ?? 0, pinned: kept.Pinned?.length ?? 0, waiting: kept.Waiting?.length ?? 0, done: kept.Done?.length ?? 0, snoozed: kept.Snoozed?.length ?? 0 }
            : inbox.data.tally,
          rows: Object.fromEntries(
            Object.entries(kept).map(([b, rs]) => [b, b === "NeedsMe" && !bucketView ? needsFilter(rs) : rs]),
          ) as typeof inbox.data.rows,
        })
      : null,
  );
  const title = $derived(bucketView ?? "Inbox");
  /** Every cached row: the values the search box suggests come from these. */
  const allRows = $derived(Object.values(inbox.data?.rows ?? {}).flat());
  const sections = $derived(
    vm
      ? vm.sections
          // Snoozed PRs are out of sight until their own list is opened.
          .filter((s) => (bucketView === null ? s.bucket !== "Snoozed" : s.bucket === bucketView))
          .map((s) => ({
            ...s,
            collapsed: bucketView === s.bucket ? (toggled[s.bucket] ?? false) : (toggled[s.bucket] ?? s.collapsed),
          }))
      : [],
  );
  const collapsed = $derived(new Map(sections.map((s) => [s.bucket, s.collapsed])));
  const resultCount = $derived(sections.reduce((n, sec) => n + sec.rows.length, 0));
  const items = $derived.by((): Item[] => {
    if (!vm) return [];
    const out: Item[] = inboxItems(sections, { row: ROW_H, header: HEADER_H });
    const bucket: Bucket = bucketView ?? "NeedsMe";
    const none = bucketView ? sections.every((s) => s.count === 0) : vm.headline.kind === "inbox-zero";
    if (none && !collapsed.get(bucket)) {
      const at = out.findIndex((i) => i.key === sectionKey(bucket));
      const words = emptyWords({ bucket: bucketView, filtering, setup });
      const zero = inboxHeadline(0) as { title: string; body: string };
      const empty: EmptyItem = {
        kind: "empty",
        key: `empty:${bucket}`,
        height: EMPTY_H,
        focusable: false,
        title: words?.title ?? zero.title,
        body: words?.body ?? zero.body,
        words,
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
  /** Needs-me rows the screen already loaded, muted repos left out; the only input to a session. */
  const needsMe = $derived(inboxWithoutMuted(inbox.data?.rows.NeedsMe ?? [], muted, (r) => r.repo_full_name));
  /** Waiting rows grouped by reason, for the collapsed Waiting header. */
  const waitingSummary = $derived.by(() => {
    const m = new Map<string, number>();
    for (const r of kept?.Waiting ?? []) m.set(r.reason, (m.get(r.reason) ?? 0) + 1);
    return [...m].map(([code, n]) => ({ ...reasonChip(code), n }));
  });
  const waitingCount = $derived(vm?.sections.find((s) => s.bucket === "Waiting")?.count ?? 0);
  /** "Today N of M cleared": the Done tally against everything that was ever asked of me. */
  const progress = $derived.by(() => {
    const t = inbox.data?.tally;
    const cleared = t?.done ?? 0;
    const total = cleared + (t?.needs_me ?? 0);
    return { cleared, total };
  });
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

  /** Esc closes the open detail and gives the list its full width back. */
  function closeDetail() {
    openedId = null;
    openedSnapshot = null;
    onclose();
  }
  $effect(() => {
    if (openedId === null) return;
    const onesc = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented) return;
      const t = e.target as HTMLElement | null;
      if (t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA" || t.tagName === "SELECT")) return;
      if (document.querySelector('[role="dialog"]')) return;
      closeDetail();
    };
    window.addEventListener("keydown", onesc);
    return () => window.removeEventListener("keydown", onesc);
  });

  $effect(() => {
    const km = keymap;
    if (!km) return;
    const has = (id: string) => km.table.some((b) => b.id === id);
    const off = [
      km.register("list.next", () => list?.moveFocusBy(1)),
      km.register("list.prev", () => list?.moveFocusBy(-1)),
      km.register("list.open", () => list?.selectFocused()),
      ...(has("row.done") ? [km.register("row.done", () => { const r = selectedRow(); if (r) void act("done", r); })] : []),
      ...(has("row.snooze") ? [km.register("row.snooze", () => { const r = selectedRow(); if (r) void act("snooze", r); })] : []),
      ...(has("row.pin") ? [km.register("row.pin", () => { const r = selectedRow(); if (r) void act("pin", r); })] : []),
      ...(has("row.open") ? [km.register("row.open", () => { const r = selectedRow(); if (r) void act("open", r); })] : []),
    ];
    return () => off.forEach((f) => f());
  });
</script>

<div class="inbox" class:split={openedRow !== null} class:dragging style:--list-w-split="{listW}px">
  <section class="pane" aria-labelledby="inbox-h">
    <div class="head">
      <div class="head-main">
        <h1 id="inbox-h" class:page={!!bucketView}>{title}</h1>
        {#if vm && !bucketView}
          {#if vm.headline.kind === "left"}
            <p class="headline" data-testid="inbox-headline" data-kind="left">
              <span class="count">{vm.headline.count}</span> left
            </p>
            <p class="subline">Sorted by priority · highest first</p>
          {:else}
            <p class="headline zero" data-testid="inbox-headline" data-kind="inbox-zero">{emptyWords({ bucket: null, filtering, setup })?.title ?? vm.headline.title}</p>
          {/if}
        {/if}
      </div>
      {#if vm && !bucketView}
        <div class="head-side">
          {#if progress.total > 0}
            <div class="progress" data-testid="inbox-progress">
              <span>Today <b>{progress.cleared}</b> of {progress.total} cleared</span>
              <span class="bar" role="progressbar" aria-label="Cleared today" aria-valuemin={0} aria-valuemax={progress.total} aria-valuenow={progress.cleared}>
                {#each progressSegments(progress.cleared, progress.total) as on}<span class="seg" class:on></span>{/each}
              </span>
            </div>
          {/if}
          {#if needsMe.length > 0 && !reviewing}
            <button type="button" class="review-btn" onclick={() => (reviewing = true)}>Review session</button>
          {/if}
        </div>
      {/if}
    </div>

    {#if !bucketView && !reviewing && reasonCounts.length > 0}
      <div class="reasons" role="toolbar" aria-label="Filter by reason" data-testid="reason-filters">
        {#each reasonCounts as c (c.code)}
          <button
            type="button"
            class="rchip tone-{c.spec.tone}"
            aria-pressed={reasonActive.includes(c.code)}
            onclick={() => toggleReason(c.code)}
          >
            <Icon name={c.spec.icon} size={12} />{c.spec.label}<span class="rn">{c.n}</span>
          </button>
        {/each}
      </div>
    {/if}

    {#if !bucketView && !reviewing && reasonCounts.length > 0}
      <div class="quick" role="toolbar" aria-label="Quick filters" data-testid="quick-filters">
        <button type="button" class="qpill" aria-pressed={reasonActive.length === 0} onclick={() => (reasonOn = [])}>All</button>
        {#each QUICK_SCOPES as q (q.id)}
          {@const codes = scopeCodes(q.codes, presentReasons)}
          <button type="button" class="qpill" data-scope={q.id} aria-pressed={codes.length > 0 && sameCodes(reasonActive, codes)} disabled={codes.length === 0} onclick={() => pickScope(codes)}>{q.label}</button>
        {/each}
      </div>
    {/if}

    {#if search && queryStore}
      <FilterChips {search} store={queryStore} rows={allRows} {resultCount} accounts={signedIn} />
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
        <ReviewSession bind:this={session} rows={needsMe} onselect={onsessionselect} onread={onreview ? (id) => { const r = needsMe.find((n) => n.node_id === id); if (r) onreview(r); } : undefined} onstate={onsession} ondone={actionsApi ? (id) => doneFromSession(id) : undefined} api={actionsApi ?? null} />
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
      <div class="keys" role="group" aria-label="Keyboard shortcuts">
        {#each KEY_HINTS as [k, l] (k)}
          <span><Kbd keys={k} />{l}</span>
        {/each}
      </div>
    {/if}
    {#if snoozing}
      <SnoozePopover
        anchor={snoozing.anchor}
        {now}
        last={lastSnooze(typeof localStorage === "undefined" ? null : localStorage)}
        onpick={(until, id) => void snoozeTo(snoozing!.row, until, id)}
        onclose={() => (snoozing = null)}
      />
    {/if}
    {#if toast}
      {#key toast.id}
        <div class="toast-host">
          <UndoToast message={toast.message} token={toast.token} api={actionsApi!} onundone={() => void refreshInbox()} ondismiss={() => (toast = null)} />
        </div>
      {/key}
    {/if}
    {#if openedRow !== null}
      <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
      <div
        class="grip"
        role="separator"
        aria-orientation="vertical"
        aria-label="Resize the list"
        aria-valuemin={MIN_W}
        aria-valuemax={MAX_W}
        aria-valuenow={listW}
        tabindex="0"
        data-testid="list-grip"
        onpointerdown={startDrag}
        onkeydown={gripKey}
        ondblclick={() => { listW = 400; saveWidth(); }}
      ></div>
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
    onback={closeDetail}
    onworktree={(r) => void act("worktree", r)}
    onreview={onreview && ((r) => { selectedId = r.node_id; onreview(r); })}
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
      {#if isCollapsed && item.bucket === "Waiting"}
        <span class="sum" data-testid="waiting-summary">
          {#each waitingSummary as w (w.code)}
            <span class="sum-chip" title={w.explanation}><Icon name={w.icon} size={11} />{w.n} {w.label}</span>
          {/each}
        </span>
      {:else if isCollapsed && item.bucket === "Done"}
        <span class="sum-note">· resurfaces automatically on new activity</span>
      {/if}
    </div>
  {:else if item.kind === "empty"}
    {@const words = item.words}
    <div class="zero-state" data-testid={words ? "inbox-empty" : "inbox-zero"}>
      <span class="rings" class:plain={words !== null} aria-hidden="true"><span class="ring r1"></span><span class="ring r2"></span><span class="core"><Icon name={words?.icon ?? "check"} size={26} /></span></span>
      <span class="zero-text">
        <strong>{item.title}</strong>
        <span class="body">{item.body}</span>
      </span>
      {#if words?.action}
        {@const action = words.action}
        <button type="button" class="btn primary" onclick={() => emptyAction(action.id)}>{action.label}</button>
      {:else if waitingCount > 0 && !bucketView}
        <button type="button" class="next-up" onclick={() => ongowaiting()}>
          <Icon name="pend" size={14} />{waitingCount} waiting on others<Kbd keys="g w" />
        </button>
      {/if}
    </div>
  {:else}
    {@const r = item.view.row}
    {@const chip = item.view.chip}
    {@const ci = ciGlyph(r.ci_state)}
    {@const rv = reviewGlyph(r.review_decision)}
    {@const diff = diffParts(r.additions, r.deletions)}
    {@const fresh = newEventsLabel(r.new_events_since_viewed)}
    {@const est = estLabel(r.est_min)}
    <div class="row" class:selected={_st.selected} data-testid="inbox-row" data-bucket={item.bucket} data-id={r.node_id}>
      <span class="who">
        <Avatar actor={actorFromLogin(r.author_login)} size={24} />
        <span class="main">
          <span class="line1">
            <span class="title" data-testid="row-title">{r.title}</span>
            {#if r.head_sha && r.last_viewed_sha && r.head_sha !== r.last_viewed_sha}
              <span class="activity-marker" data-testid="new-activity-marker"><Icon name="rereview" size={11} />back · new activity</span>
            {/if}
          </span>
          <span class="sub">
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
            <span data-testid="row-ref">{r.repo_full_name}#{r.number}</span>
            {#if multiAccount}
              <span class="acct" data-testid="row-account" title="GitHub account">{accountOf(r.repo_full_name.split("/")[0]) ?? "?"}</span>
            {/if}
            <span aria-hidden="true">·</span>
            <span data-testid="row-author">{r.author_login ?? "unknown"}</span>
            {#if item.bucket === "NeedsMe"}
              <span class="why" data-testid="reason-explanation">{chip.explanation}</span>
            {/if}
          </span>
        </span>
      </span>
      {#if _st.selected && openedRow === null}
        <span class="actions" role="group" aria-label="Row actions">
          <button type="button" aria-label="Done" title="Done (e)" onclick={() => void act("done", r)}><Icon name="check" size={14} /><Kbd keys="e" /></button>
          <button type="button" aria-label="Snooze" title="Snooze (s)" onclick={() => void act("snooze", r)}><Icon name="snooze" size={14} /><Kbd keys="s" /></button>
          <button type="button" aria-label={r.pinned ? "Unpin" : "Pin"} title="Pin (p)" onclick={() => void act("pin", r)}><Icon name="pin" size={14} /><Kbd keys="p" /></button>
          <button type="button" aria-label="Open in browser" title="Open (o)" onclick={() => void act("open", r)}><Icon name="open" size={14} /><Kbd keys="o" /></button>
          <button type="button" aria-label="Open in worktree" title="Worktree (w)" onclick={() => void act("worktree", r)}><Icon name="worktree" size={14} /><Kbd keys="w" /></button>
        </span>
      {:else}
        <span class="meta">
          {#if fresh}<span class="fresh" data-testid="row-new-events"><Icon name="reply" size={12} />{fresh}</span>{/if}
          <span class="glyph tone-{ci.tone}" data-testid="row-ci" data-state={ci.state} title={ci.label}>
            <Icon name={ci.icon} size={14} /><span class="sr">{ci.label}</span>
          </span>
          {#if rv}
            <span class="glyph rev tone-{rv.tone}" data-testid="row-review" data-state={rv.state} title={rv.label}>
              <Icon name={rv.icon} size={13} /><span class="rv-text">{rv.label}</span>
            </span>
          {/if}
          {#if diff.add !== null}<span class="add" data-testid="row-add">{diff.add}</span>{/if}
          {#if diff.del !== null}<span class="del" data-testid="row-del">{diff.del}</span>{/if}
          {#if est}<span class="est" data-testid="row-est" title="Estimated review time">{est}</span>{/if}
          <time datetime={r.remote_updated_at} data-testid="row-age">{formatAge(r.remote_updated_at, now)}</time>
        </span>
      {/if}
    </div>
  {/if}
{/snippet}

<style>
  .acct { font: var(--t-chip); padding: 0 6px; border-radius: 999px; border: 1px solid var(--border); color: var(--text-2); }
  .fresh {
    display: inline-flex;
    align-items: center;
    gap: var(--s-1);
    font: var(--t-label);
    font-weight: 600;
    color: var(--needs-fg);
  }
  .inbox {
    height: 100%;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    /* One definite row: the list scrolls inside it and the hints stay at the bottom. */
    grid-template-rows: minmax(0, 1fr);
  }
  .inbox.dragging { user-select: none; cursor: col-resize; }
  /* A PR is open: the list narrows to a compact column and the detail takes the rest. */
  .inbox.split {
    grid-template-columns: minmax(300px, var(--list-w-split)) minmax(0, 1fr);
  }
  .inbox:not(.split) :global(.detail) {
    display: none;
  }
  .quick { display: none; }
  .split .quick { display: flex; flex-wrap: wrap; gap: var(--s-1_5); }
  .qpill {
    height: 28px;
    padding: 0 var(--s-3);
    border: 1px solid var(--border);
    border-radius: var(--r-pill);
    background: var(--surface);
    color: var(--text-2);
    font: var(--t-chip);
    font-weight: 500;
    cursor: pointer;
  }
  .qpill:hover:not(:disabled) { background: var(--hover); }
  .qpill:disabled { opacity: 0.45; cursor: default; }
  .qpill[aria-pressed="true"] { background: var(--text); border-color: var(--text); color: var(--bg); }
  /* The progress bar is for the wide list; the Review session button beside it stays. */
  .split .progress,
  .split .reasons,
  .split .keys,
  .split .subline,
  .split .sum,
  .split .sum-note {
    display: none;
  }
  .split .headline .count {
    font-size: 28px;
  }
  .split .pane {
    padding: 18px var(--s-3) 0;
  }
  .split .row {
    gap: var(--s-2);
    padding: 0 var(--s-3);
  }
  .split .rv-text,
  .split .add,
  .split .del,
  .split .glyph:not(.tone-fail) {
    display: none;
  }
  .split .who :global(.av) {
    display: none;
  }
  .pane {
    position: relative;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    padding: 22px var(--s-7) 0;
    gap: var(--s-3);
  }
  .head {
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: var(--s-4);
  }
  .head-main {
    display: grid;
    grid-template-columns: auto 1fr;
    column-gap: var(--s-3);
    align-items: baseline;
  }
  .head-side {
    display: flex;
    align-items: center;
    gap: var(--s-4);
  }
  h1 {
    grid-column: 1 / -1;
    margin: 0 0 var(--s-1);
    font: var(--t-label);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--muted);
  }
  /* A list of its own is a page like Repos and Worktrees, with their title. */
  h1.page { font: var(--t-count); font-size: 44px; line-height: 1.1; letter-spacing: -0.02em; text-transform: none; color: var(--text); }
  .split h1.page { font-size: 26px; }
  .headline {
    margin: 0;
    font: var(--t-heading);
    color: var(--muted);
  }
  .headline.zero {
    grid-column: 1 / -1;
    font: var(--t-title);
    color: var(--text);
  }
  .subline {
    margin: 0;
    color: var(--muted);
  }
  .progress {
    display: flex;
    flex-direction: column;
    gap: var(--s-1_5);
    min-width: 168px;
    color: var(--text-2);
    font: var(--t-chip);
    font-weight: 500;
  }
  .progress b {
    font-variant-numeric: tabular-nums;
    color: var(--text);
  }
  .bar {
    display: flex;
    gap: 3px;
  }
  .seg {
    flex: 1;
    height: 5px;
    border-radius: 3px;
    background: var(--border);
  }
  .seg.on { background: var(--needs); }
  .reasons {
    display: flex;
    flex-wrap: wrap;
    gap: var(--s-1_5);
  }
  .rchip {
    display: inline-flex;
    align-items: center;
    gap: var(--s-1);
    height: 26px;
    padding: 0 var(--s-2);
    border: 1px solid var(--border);
    border-radius: var(--r-pill);
    background: var(--surface);
    color: var(--text-2);
    font: var(--t-chip);
    font-weight: 500;
    cursor: pointer;
  }
  .rchip:hover {
    background: var(--hover);
  }
  .rchip[aria-pressed="true"] {
    border-color: var(--needs);
    background: var(--needs-bg);
    color: var(--needs-fg);
  }
  .rn {
    font: var(--t-mono);
    font-size: 11px;
    color: var(--muted);
  }
  .grip {
    position: absolute;
    top: 0;
    bottom: 0;
    right: -4px;
    width: 8px;
    z-index: 5;
    cursor: col-resize;
    touch-action: none;
  }
  .grip::after {
    content: "";
    position: absolute;
    top: 0;
    bottom: 0;
    left: 3px;
    width: 2px;
    background: transparent;
    transition: background var(--dur-fast);
  }
  .grip:hover::after,
  .dragging .grip::after,
  .grip:focus-visible::after { background: var(--needs); }
  .grip:focus-visible { outline: none; }
  /* Pinned to the bottom of the pane: only the list above scrolls. */
  .keys {
    flex: none;
    display: flex;
    flex-wrap: wrap;
    gap: var(--s-1) var(--s-3);
    padding: var(--s-2) 0 var(--s-3);
    border-top: 1px solid var(--border);
    font-size: 11.5px;
    color: var(--muted);
    font: var(--t-chip);
    font-weight: 500;
  }
  .keys span {
    display: inline-flex;
    align-items: center;
    gap: var(--s-1_5);
  }
  .toast-host {
    position: fixed;
    left: 50%;
    bottom: 44px;
    transform: translateX(-50%);
    z-index: 40;
  }
  .headline .count {
    font: var(--t-count);
    letter-spacing: -0.02em;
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
    flex: none;
    align-self: flex-start;
    margin: 0 0 var(--s-3);
  }
  .session {
    flex: 1 1 auto;
    min-height: 0;
    display: flex;
    flex-direction: column;
    gap: var(--s-2);
    overflow: hidden;
  }
  .session > :global(.review-session) { flex: 1 1 auto; height: auto; }
  .banner {
    display: flex;
    gap: var(--s-2);
    align-items: flex-start;
    padding: var(--s-3) var(--s-4);
    border-radius: var(--r-lg);
    background: var(--attn-bg);
    color: var(--attn-fg);
  }
  .banner strong {
    font-weight: 600;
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
    gap: var(--s-2);
  }
  .sum {
    display: inline-flex;
    gap: var(--s-1_5);
    padding-bottom: 2px;
  }
  .sum-chip {
    display: inline-flex;
    align-items: center;
    gap: var(--s-1);
    padding: 1px var(--s-2);
    border-radius: var(--r-pill);
    background: var(--wait-bg);
    color: var(--wait-fg);
    font: var(--t-label);
    font-size: 10.5px;
  }
  .sum-note {
    padding-bottom: 5px;
    color: var(--muted);
    font: var(--t-chip);
    font-weight: 400;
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
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--s-4);
    text-align: center;
    color: var(--text-2);
  }
  .zero-text {
    display: flex;
    flex-direction: column;
    gap: var(--s-1);
  }
  .zero-text strong {
    font: var(--t-title);
    color: var(--text);
  }
  .rings {
    position: relative;
    width: 96px;
    height: 96px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--ok-fg);
  }
  .rings.plain { color: var(--muted); }
  .zero-state .body { max-width: 52ch; }
  .ring {
    position: absolute;
    border: 1px solid var(--border-2);
    border-radius: var(--r-pill);
  }
  .r1 { inset: 0; opacity: 0.5; }
  .r2 { inset: 14px; }
  .core {
    display: inline-flex;
  }
  .next-up {
    display: inline-flex;
    align-items: center;
    gap: var(--s-2);
    height: 30px;
    padding: 0 var(--s-3);
    border: 1px solid var(--border);
    border-radius: var(--r-pill);
    background: var(--surface);
    color: var(--text-2);
    font: var(--t-chip);
    font-weight: 500;
    cursor: pointer;
  }
  .next-up:hover {
    background: var(--hover);
  }
  .row {
    height: 100%;
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    gap: var(--s-3);
    padding: 0 var(--s-3);
    border-radius: var(--r-lg);
  }
  .row {
    cursor: pointer;
  }
  .row:hover {
    background: var(--hover);
  }
  .row.selected {
    background: var(--surface);
    box-shadow: inset 0 0 0 1.5px var(--needs), var(--shadow-pop);
  }
  .who {
    min-width: 0;
    display: flex;
    align-items: center;
    gap: var(--s-2);
  }
  .line1 {
    display: flex;
    align-items: center;
    gap: var(--s-2);
    min-width: 0;
  }
  .actions {
    display: inline-flex;
    gap: var(--s-1);
  }
  .actions button {
    display: inline-flex;
    align-items: center;
    gap: var(--s-1);
    height: 28px;
    padding: 0 var(--s-1_5);
    border: 1px solid var(--border-2);
    border-radius: var(--r-md);
    background: var(--surface);
    color: var(--text-2);
    cursor: pointer;
  }
  .actions button:hover {
    background: var(--hover);
    color: var(--text);
  }
  .rev {
    gap: var(--s-1);
    font: var(--t-chip);
    font-weight: 500;
  }
  .chip {
    justify-self: start;
    display: inline-flex;
    align-items: center;
    gap: var(--s-1);
    flex: none;
    height: 22px;
    padding: 0 var(--s-2) 0 var(--s-1_5);
    border-radius: var(--r-sm);
    font: var(--t-chip);
    font-weight: 500;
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
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: var(--s-1);
    padding: 1px var(--s-1_5);
    border: 1px dashed var(--needs);
    border-radius: var(--r-xs);
    color: var(--needs-fg);
    font: var(--t-label);
    font-size: 10.5px;
  }
  .why {
    font: var(--t-chip);
    font-weight: 400;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .sub {
    display: flex;
    gap: var(--s-1_5);
    min-width: 0;
    white-space: nowrap;
    font: var(--t-mono);
    color: var(--muted);
  }
  /* Repo and author may be very long: they give way (with an ellipsis) before the
     reason text does, and never push the age and CI glyphs out of the row. */
  .sub { overflow: hidden; }
  .sub { align-items: center; }
  .sub > :not(.why) {
    flex: 0 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .sub > [data-testid="row-ref"] { flex-shrink: 1; }
  .sub > [data-testid="row-author"] { flex-shrink: 4; }
  /* One loud thing per row: the chip says why; the longer explanation lives in its tooltip and the detail. */
  .sub > .why { display: none; }
  .sub > span[aria-hidden="true"] { flex: none; }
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
  .est { color: var(--muted); font-variant-numeric: tabular-nums; white-space: nowrap; }
  .add { color: var(--ok-fg); }
  .del { color: var(--fail-fg); }
  /* Under 1100 px the open detail replaces the list; Esc or Back returns (DESIGN.md "Responsive"). */
  @media (max-width: 1099px) {
    .inbox.split {
      grid-template-columns: minmax(0, 1fr);
    }
    .inbox.split .pane {
      display: none;
    }
  }
  /* Narrow: the reason filters scroll sideways instead of wrapping, and the hints go. */
  @media (max-width: 1000px) {
    .reasons {
      flex-wrap: nowrap;
      overflow-x: auto;
      padding-bottom: var(--s-1);
    }
    .rchip {
      flex: none;
    }
    .subline,
    .keys {
      display: none;
    }
    .head-main {
      grid-template-columns: auto;
    }
  }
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
      gap: var(--s-2);
    }
    .add,
    .del {
      display: none;
    }
    .rv-text {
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
