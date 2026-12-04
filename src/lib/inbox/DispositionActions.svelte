<script lang="ts">
  import type { Api } from "../api";
  import type { InboxRow, UndoToken_Serialize } from "../bindings";
  import UndoToast from "./UndoToast.svelte";

  let {
    row,
    api,
    refresh = async () => {},
    now = Date.now(),
  }: {
    row: InboxRow;
    api: Pick<Api, "markDone" | "snooze" | "pin" | "unpin" | "undo">;
    refresh?: () => Promise<void>;
    now?: number;
  } = $props();

  let duration = $state("tomorrow");
  /** The custom choice: a local "YYYY-MM-DDTHH:mm" from the datetime-local input. */
  let customAt = $state("");
  let busy = $state(false);
  let toast = $state<{ id: number; message: string; token: UndoToken_Serialize } | null>(null);
  let toastSeq = 0;
  let notice = $state<string | null>(null);
  let error = $state<string | null>(null);

  /** Snooze presets (U45): fixed lengths, tomorrow 08:00 local, or a picked date and time. */
  const HOUR = 60 * 60 * 1000;
  const lengths: Readonly<Record<string, { label: string; ms: number }>> = {
    "1h": { label: "1 hour", ms: HOUR },
    "4h": { label: "4 hours", ms: 4 * HOUR },
  };

  const utc = (d: Date) => d.toISOString().replace(/\.\d{3}Z$/, "Z");

  /** The deadline and the words for it, or null when a custom time is missing or not in the future. */
  function choose(): { until: string; message: string } | null {
    if (duration === "custom") {
      const at = new Date(customAt);
      if (customAt === "" || Number.isNaN(at.getTime()) || at.getTime() <= now) return null;
      return { until: utc(at), message: `Snoozed until ${customAt.replace("T", " ")}.` };
    }
    if (duration === "tomorrow") {
      const d = new Date(now);
      const at = new Date(d.getFullYear(), d.getMonth(), d.getDate() + 1, 8, 0, 0, 0);
      return { until: utc(at), message: "Snoozed until tomorrow at 08:00." };
    }
    const choice = lengths[duration] ?? lengths["1h"];
    return { until: utc(new Date(now + choice.ms)), message: `Snoozed for ${choice.label}.` };
  }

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

  function snooze() {
    const pick = choose();
    if (!pick) {
      error = "Pick a date and time in the future to snooze until.";
      return;
    }
    return run(() => api.snooze(row.node_id, pick.until), pick.message);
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
  <button type="button" disabled={busy} onclick={markDone} data-testid="mark-done">Mark done</button>
  <div class="snooze-row">
    <label for="snooze-duration">Snooze</label>
    <select id="snooze-duration" aria-label="Snooze duration" bind:value={duration} disabled={busy}>
      <option value="1h">1 hour</option>
      <option value="4h">4 hours</option>
      <option value="tomorrow">Tomorrow</option>
      <option value="custom">Custom</option>
    </select>
    {#if duration === "custom"}
      <input type="datetime-local" aria-label="Snooze until" bind:value={customAt} disabled={busy} data-testid="snooze-custom" />
    {/if}
    <button type="button" disabled={busy} onclick={snooze} data-testid="snooze">Snooze</button>
  </div>
  <button type="button" disabled={busy} onclick={togglePin} data-testid="toggle-pin">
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
  .actions { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s-2); margin: 0 0 var(--s-4); }
  button, select, input { border: 1px solid var(--border); border-radius: var(--r-sm); padding: var(--s-1) var(--s-2); background: var(--surface); color: var(--text); font: var(--t-chip); }
  button { cursor: pointer; }
  button:disabled, select:disabled, input:disabled { opacity: .55; cursor: default; }
  .snooze-row { display: flex; align-items: center; gap: var(--s-1); }
  label { font: var(--t-label); color: var(--text-2); }
  .toast { display: flex; align-items: center; gap: var(--s-2); padding: var(--s-1) var(--s-2); border-radius: var(--r-sm); background: var(--surface); color: var(--text); font: var(--t-body); }
  .error { flex-basis: 100%; margin: 0; color: var(--fail-fg); font: var(--t-body); }
</style>
