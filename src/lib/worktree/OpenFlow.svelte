<script lang="ts">
  // G3, W8, W9: one action from a PR to its worktree. Confirm (path, fetch,
  // launch), then live progress from the worktree://progress events, then
  // ready. Esc on the confirmation closes it; Esc during progress calls
  // cancel_open_worktree (the Progress component reports the Esc). The launch
  // choice travels to onready with the recorded worktree.
  import { onMount } from "svelte";
  import type { Api } from "../api";
  import type { WorktreeInfo_Serialize } from "../bindings";
  import OpenConfirm from "./OpenConfirm.svelte";
  import Progress from "./Progress.svelte";
  import { stepFor, type LaunchChoice, type OpenPlan, type ProgressStep } from "./openFlow";

  let {
    api,
    prId,
    plan,
    onready = () => {},
    onclose = () => {},
  }: {
    api: Pick<Api, "openWorktree" | "cancelOpenWorktree" | "onWorktreeProgress">;
    prId: string;
    plan: OpenPlan;
    onready?: (info: WorktreeInfo_Serialize, launch: LaunchChoice) => void;
    onclose?: () => void;
  } = $props();

  let phase = $state<"confirm" | "progress" | "ready" | "failed">("confirm");
  let steps = $state<ProgressStep[]>([]);
  let failure = $state<string | null>(null);
  let unlisten: (() => void) | undefined;

  function stop() {
    unlisten?.();
    unlisten = undefined;
  }
  onMount(() => stop);

  async function confirm(chosen: OpenPlan) {
    phase = "progress";
    steps = [];
    const off = await api.onWorktreeProgress((e) => {
      if (e.pr_id !== prId) return;
      const s = stepFor(e);
      if (s) steps = [...steps, s];
    });
    unlisten = off;
    const r = await api.openWorktree(prId);
    stop();
    if ("ok" in r) {
      phase = "ready";
      onready(r.ok, chosen.launch);
    } else if (r.error === "Cancelled") {
      onclose();
    } else {
      failure = r.error;
      phase = "failed";
    }
  }

  function cancel() {
    void api.cancelOpenWorktree(prId);
  }

  function onkey(e: KeyboardEvent) {
    if (e.key !== "Escape" || phase === "progress") return;
    e.preventDefault();
    onclose();
  }
</script>

<svelte:window onkeydown={onkey} />

<div class="open-flow" role="dialog" aria-modal="true" aria-label="Open worktree" data-phase={phase}>
  {#if phase === "confirm"}
    <OpenConfirm {plan} onconfirm={confirm} oncancel={onclose} />
  {:else if phase === "failed"}
    <p role="alert" data-testid="open-failed">The worktree could not be opened ({failure}).</p>
    <button type="button" onclick={onclose}>Close</button>
  {:else}
    <Progress {steps} oncancel={cancel} />
    {#if phase === "ready"}
      <button type="button" onclick={onclose}>Close</button>
    {/if}
  {/if}
</div>

<style>
  .open-flow { position: fixed; top: 20%; left: 50%; transform: translateX(-50%); width: min(560px, calc(100vw - 32px)); background: var(--surface); color: var(--text); border: 1px solid var(--border); border-radius: var(--r-sm); padding: var(--s-2); }
</style>
