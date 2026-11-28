<script lang="ts">
  // U25: the undo toast after done, snooze or pin. It stays 6 seconds; the
  // Undo button hands the disposition's token to the restore command (api.undo),
  // which restores the prior state in one backend call.
  import type { Api } from "../api";
  import type { UndoToken_Serialize } from "../bindings";

  export const UNDO_TOAST_MS = 6000;

  let {
    message,
    token,
    api,
    durationMs = UNDO_TOAST_MS,
    onundone = () => {},
    ondismiss = () => {},
  }: {
    message: string;
    token: UndoToken_Serialize;
    api: Pick<Api, "undo">;
    durationMs?: number;
    onundone?: () => void;
    ondismiss?: () => void;
  } = $props();

  let busy = $state(false);
  let error = $state<string | null>(null);
  let visible = $state(true);

  $effect(() => {
    if (!visible) return;
    const timer = setTimeout(() => {
      if (busy) return;
      visible = false;
      ondismiss();
    }, durationMs);
    return () => clearTimeout(timer);
  });

  async function undo() {
    if (busy) return;
    busy = true;
    error = null;
    try {
      const result = await api.undo(token);
      if ("error" in result) {
        error = "The action could not be undone. Try again.";
        return;
      }
      visible = false;
      onundone();
    } catch {
      error = "The action could not be undone. Try again.";
    } finally {
      busy = false;
    }
  }
</script>

{#if visible}
  <div class="toast" role="status" data-testid="undo-toast">
    <span>{message}</span>
    <button type="button" disabled={busy} onclick={undo} data-testid="undo">Undo</button>
    {#if error}<span class="error" role="alert">{error}</span>{/if}
  </div>
{/if}

<style>
  .toast { display: flex; align-items: center; gap: var(--s-2); padding: var(--s-1) var(--s-2); border-radius: var(--r-sm); background: var(--surface); color: var(--text); font: var(--t-body); }
  button { border: 1px solid var(--border); border-radius: var(--r-sm); padding: var(--s-1) var(--s-2); background: var(--surface); color: var(--text); font: var(--t-chip); cursor: pointer; }
  button:disabled { opacity: .55; cursor: default; }
  .error { color: var(--fail-fg); }
</style>
