<script lang="ts">
  import type { Api } from "../api";
  import type { InboxRow, UndoToken_Serialize } from "../bindings";
  import UndoToast from "./UndoToast.svelte";
  import SnoozePopover from "./SnoozePopover.svelte";
  import { lastSnooze, type SnoozeId } from "./snooze";

  let {
    row,
    api,
    refresh = async () => {},
    now = Date.now(),
  }: {
    row: InboxRow;
    api: Pick<Api, "markDone" | "snooze" | "unsnooze" | "pin" | "unpin" | "undo">;
    refresh?: () => Promise<void>;
    now?: number;
  } = $props();

  let busy = $state(false);
  let toast = $state<{ id: number; message: string; token: UndoToken_Serialize } | null>(null);
  let toastSeq = 0;
  let notice = $state<string | null>(null);
  let error = $state<string | null>(null);
  /** The Snooze button the menu hangs from; null while the menu is closed. */
  let snoozeBtn = $state<HTMLElement | null>(null);
  let menuOpen = $state(false);

  /** The words for a snooze; the deadline itself comes from the menu (DESIGN.md "Snooze (s)"). */
  const SNOOZED: Readonly<Record<Exclude<SnoozeId, "custom">, string>> = {
    "1h": "Snoozed for 1 hour.",
    "4h": "Snoozed for 4 hours.",
    tomorrow: "Snoozed until tomorrow at 09:00.",
    week: "Snoozed until next Monday at 09:00.",
  };

  async function run(action: () => ReturnType<Api["markDone"]>, success: string) {
    if (busy) return;
    busy = true;
    error = null;
    try {
      const result = await action();
      if ("error" in result) {
        error = "This local action could not be saved. Try again.";
        return;
      }
      notice = null;
      toast = { id: ++toastSeq, message: success, token: result.ok };
      try {
        await refresh();
      } catch {
        // Keep the success and undo affordance even if refreshing the list fails.
      }
    } catch {
      error = "This local action could not be saved. Try again.";
    } finally {
      busy = false;
    }
  }

  function markDone() {
    return run(() => api.markDone(row.node_id), "Marked done.");
  }

  function snoozeTo(until: string, id: SnoozeId) {
    menuOpen = false;
    if (id !== "custom") {
      try {
        localStorage.setItem("octoloco.snooze.last", id);
      } catch {
        // storage unavailable: Enter repeats tomorrow
      }
    }
    const message = id === "custom" ? `Snoozed until ${new Date(until).toLocaleString()}.` : SNOOZED[id];
    return run(() => api.snooze(row.node_id, until), message);
  }

  function togglePin() {
    return row.pinned
      ? run(() => api.unpin(row.node_id), "Unpinned.")
      : run(() => api.pin(row.node_id), "Pinned.");
  }

  async function undone() {
    toast = null;
    notice = "Action undone.";
    try {
      await refresh();
    } catch {
      // Keep the undo confirmation visible if refresh fails.
    }
  }

  function dismissed() {
    toast = null;
  }
</script>

<section class="actions" aria-label="Local PR actions" data-testid="disposition-actions">
  <button type="button" class="btn primary" disabled={busy} onclick={markDone} data-testid="mark-done">Mark done</button>
  {#if row.disposition === "SNOOZED"}
    <button type="button" class="btn" disabled={busy} onclick={() => run(() => api.unsnooze(row.node_id), "Back in the inbox.")} data-testid="unsnooze">Unsnooze</button>
  {/if}
  <button type="button" class="btn" disabled={busy} bind:this={snoozeBtn} aria-haspopup="menu" aria-expanded={menuOpen} onclick={() => (menuOpen = !menuOpen)} data-testid="snooze">
    Snooze
  </button>
  {#if menuOpen}
    <SnoozePopover
      anchor={snoozeBtn}
      {now}
      last={lastSnooze(typeof localStorage === "undefined" ? null : localStorage)}
      onpick={(until, id) => void snoozeTo(until, id)}
      onclose={() => (menuOpen = false)}
    />
  {/if}
  <button type="button" class="btn" disabled={busy} onclick={togglePin} data-testid="toggle-pin">
    {row.pinned ? "Unpin" : "Pin"}
  </button>
  {#if toast}
    {#key toast.id}
      <UndoToast message={toast.message} token={toast.token} {api} onundone={undone} ondismiss={dismissed} />
    {/key}
  {:else if notice}
    <div class="toast" role="status" data-testid="undo-notice">{notice}</div>
  {/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}
</section>

<style>
  .actions { display: contents; }
  .toast { display: flex; align-items: center; gap: var(--s-2); padding: var(--s-1) var(--s-2); border-radius: var(--r-sm); background: var(--surface); color: var(--text); font: var(--t-body); }
  .error { flex-basis: 100%; margin: 0; color: var(--fail-fg); font: var(--t-body); }
</style>
