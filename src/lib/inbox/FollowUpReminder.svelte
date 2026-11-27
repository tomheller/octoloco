<script lang="ts">
  // I14: a private follow-up reminder on a Waiting PR. Local only; a due
  // reminder never moves the PR out of Waiting or touches GitHub.
  import type { Api } from "../api";
  import type { InboxRow } from "../bindings";

  let {
    row,
    api,
    now = Date.now(),
  }: {
    row: InboxRow;
    api: Pick<Api, "setPrReminder" | "clearPrReminder" | "getPrReminder">;
    now?: number;
  } = $props();

  const HOUR = 60 * 60 * 1000;
  const presets: Readonly<Record<string, { label: string; ms: number }>> = {
    "1h": { label: "1 hour", ms: HOUR },
    "1d": { label: "1 day", ms: 24 * HOUR },
    "3d": { label: "3 days", ms: 72 * HOUR },
    "1w": { label: "1 week", ms: 168 * HOUR },
  };

  let dueAt = $state<string | null>(null);
  let choice = $state("1d");
  let busy = $state(false);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let clock = $state(0);
  let loadedFor = "";

  const due = $derived(dueAt !== null && Date.parse(dueAt) <= clock);
  const waiting = $derived(row.bucket === "WAITING");

  function iso(ms: number): string {
    return new Date(ms).toISOString().replace(/\.\d{3}Z$/, "Z");
  }

  $effect(() => {
    const id = row.node_id;
    if (loadedFor === id) return;
    loadedFor = id;
    dueAt = null;
    notice = null;
    error = null;
    api
      .getPrReminder(id)
      .then((r) => {
        if (loadedFor !== id) return;
        if ("ok" in r) dueAt = r.ok;
        else error = "The reminder could not be read.";
      })
      .catch(() => {
        if (loadedFor === id) error = "The reminder could not be read.";
      });
  });

  $effect(() => {
    clock = now;
    const t = setInterval(() => (clock = Date.now()), 30_000);
    return () => clearInterval(t);
  });

  async function save(next: string, message: string) {
    if (busy) return;
    busy = true;
    error = null;
    try {
      const r = await api.setPrReminder(row.node_id, next);
      if ("error" in r) {
        error = "The reminder could not be saved. Try again.";
        return;
      }
      dueAt = next;
      notice = message;
    } catch {
      error = "The reminder could not be saved. Try again.";
    } finally {
      busy = false;
    }
  }

  async function remove(message: string) {
    if (busy) return;
    busy = true;
    error = null;
    try {
      const r = await api.clearPrReminder(row.node_id);
      if ("error" in r) {
        error = "The reminder could not be cleared. Try again.";
        return;
      }
      dueAt = null;
      notice = message;
    } catch {
      error = "The reminder could not be cleared. Try again.";
    } finally {
      busy = false;
    }
  }

  const set = () => save(iso(clock + (presets[choice] ?? presets["1d"]).ms), `Reminder set for ${(presets[choice] ?? presets["1d"]).label} from now.`);
  const snooze = () => save(iso(clock + (presets[choice] ?? presets["1d"]).ms), `Reminder snoozed for ${(presets[choice] ?? presets["1d"]).label}.`);
  const clear = () => remove("Reminder cleared.");
  const dismiss = () => remove("Reminder dismissed.");
</script>

{#if waiting}
  <section class="reminder" class:due aria-label="Follow-up reminder" data-testid="follow-up-reminder" data-due={due ? "true" : "false"}>
    <h3>Follow-up reminder</h3>
    {#if dueAt}
      <p data-testid="reminder-due" role={due ? "status" : undefined}>
        {#if due}Follow-up due since <time datetime={dueAt}>{dueAt}</time>.{:else}Reminder due <time datetime={dueAt}>{dueAt}</time>.{/if}
      </p>
    {:else}
      <p class="hint">No reminder set.</p>
    {/if}
    <div class="row">
      <label for="reminder-after">{dueAt ? "Snooze for" : "Remind me in"}</label>
      <select id="reminder-after" aria-label="Reminder delay" bind:value={choice} disabled={busy}>
        {#each Object.entries(presets) as [key, p] (key)}<option value={key}>{p.label}</option>{/each}
      </select>
      {#if dueAt}
        <button type="button" disabled={busy} onclick={snooze} data-testid="reminder-snooze">Snooze</button>
        {#if due}<button type="button" disabled={busy} onclick={dismiss} data-testid="reminder-dismiss">Dismiss</button>{/if}
        <button type="button" disabled={busy} onclick={clear} data-testid="reminder-clear">Clear</button>
      {:else}
        <button type="button" disabled={busy} onclick={set} data-testid="reminder-set">Set reminder</button>
      {/if}
    </div>
    <p class="hint" data-testid="reminder-note">Local only. A reminder never moves this PR into Needs me; it stays in Waiting.</p>
    {#if notice}<p role="status" data-testid="reminder-notice">{notice}</p>{/if}
    {#if error}<p class="error" role="alert">{error}</p>{/if}
  </section>
{/if}

<style>
  .reminder { margin: 0 0 var(--s-4); padding: var(--s-2); border: 1px solid var(--border); border-radius: var(--r-sm); background: var(--surface); }
  .reminder.due { border-color: var(--text-2); border-left-width: 3px; }
  h3 { margin: 0 0 var(--s-1); font: var(--t-label); color: var(--text-2); }
  p { margin: var(--s-1) 0; font: var(--t-body); color: var(--text); }
  .hint { color: var(--text-2); }
  .row { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s-1); }
  label { font: var(--t-label); color: var(--text-2); }
  button, select { border: 1px solid var(--border); border-radius: var(--r-sm); padding: var(--s-1) var(--s-2); background: var(--surface); color: var(--text); font: var(--t-chip); }
  button { cursor: pointer; }
  button:disabled, select:disabled { opacity: .55; cursor: default; }
  .error { color: var(--fail-fg); }
</style>
