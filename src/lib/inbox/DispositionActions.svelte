<script lang="ts">
  import type { Api } from "../api";
  import type { InboxRow, UndoToken_Serialize } from "../bindings";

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

  let duration = $state("1d");
  let busy = $state(false);
  let undoToken = $state<UndoToken_Serialize | null>(null);
  let notice = $state<string | null>(null);
  let error = $state<string | null>(null);

  const durations: Readonly<Record<string, { label: string; ms: number }>> = {
    "1h": { label: "1 hour", ms: 60 * 60 * 1000 },
    "1d": { label: "1 day", ms: 24 * 60 * 60 * 1000 },
    "1w": { label: "1 week", ms: 7 * 24 * 60 * 60 * 1000 },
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
      undoToken = result.ok;
      notice = success;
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
    const choice = durations[duration] ?? durations["1d"];
    const until = new Date(now + choice.ms).toISOString().replace(/\.\d{3}Z$/, "Z");
    return run(() => api.snooze(row.node_id, until), `Snoozed for ${choice.label}.`);
  }

  function togglePin() {
    return row.pinned
      ? run(() => api.unpin(row.node_id), "Unpinned.")
      : run(() => api.pin(row.node_id), "Pinned.");
  }

  async function undo() {
    const token = undoToken;
    if (!token || busy) return;
    busy = true;
    error = null;
    try {
      const result = await api.undo(token);
      if ("error" in result) {
        error = "The action could not be undone. Try again.";
        return;
      }
      undoToken = null;
      notice = "Action undone.";
      try {
        await refresh();
      } catch {
        // Keep the undo confirmation visible if refresh fails.
      }
    } catch {
      error = "The action could not be undone. Try again.";
    } finally {
      busy = false;
    }
  }
</script>

<section class="actions" aria-label="Local PR actions" data-testid="disposition-actions">
  <button type="button" disabled={busy} onclick={markDone} data-testid="mark-done">Mark done</button>
  <div class="snooze-row">
    <label for="snooze-duration">Snooze</label>
    <select id="snooze-duration" aria-label="Snooze duration" bind:value={duration} disabled={busy}>
      <option value="1h">1 hour</option>
      <option value="1d">1 day</option>
      <option value="1w">1 week</option>
    </select>
    <button type="button" disabled={busy} onclick={snooze} data-testid="snooze">Snooze</button>
  </div>
  <button type="button" disabled={busy} onclick={togglePin} data-testid="toggle-pin">
    {row.pinned ? "Unpin" : "Pin"}
  </button>
  {#if notice}
    <div class="toast" role="status" data-testid="undo-toast">
      <span>{notice}</span>
      {#if undoToken}<button type="button" disabled={busy} onclick={undo} data-testid="undo">Undo</button>{/if}
    </div>
  {/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}
</section>

<style>
  .actions { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s-2); margin: 0 0 var(--s-4); }
  button, select { border: 1px solid var(--border); border-radius: var(--r-sm); padding: var(--s-1) var(--s-2); background: var(--surface); color: var(--text); font: var(--t-chip); }
  button { cursor: pointer; }
  button:disabled, select:disabled { opacity: .55; cursor: default; }
  .snooze-row { display: flex; align-items: center; gap: var(--s-1); }
  label { font: var(--t-label); color: var(--text-2); }
  .toast { display: flex; align-items: center; gap: var(--s-2); padding: var(--s-1) var(--s-2); border-radius: var(--r-sm); background: var(--surface-2); color: var(--text); font: var(--t-body); }
  .error { flex-basis: 100%; margin: 0; color: var(--fail-fg); font: var(--t-body); }
</style>
