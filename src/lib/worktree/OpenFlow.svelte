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
  import { isFailure, MESSAGES } from "../repos/failures";
  import LocateClone from "./LocateClone.svelte";
  import { stepFor, type LaunchChoice, type OpenPlan, type ProgressStep } from "./openFlow";

  let {
    api,
    prId,
    plan,
    repoId,
    repoFullName,
    onready = () => {},
    onclose = () => {},
  }: {
    api: Pick<Api, "openWorktree" | "cancelOpenWorktree" | "onWorktreeProgress" | "setRepoLocalPath" | "cloneRepo" | "cancelCloneRepo">;
    prId: string;
    plan: OpenPlan;
    /** The PR's repo, for Locate clone (W10) when it has no local clone. */
    repoId: number;
    repoFullName: string;
    onready?: (info: WorktreeInfo_Serialize, launch: LaunchChoice) => void;
    onclose?: () => void;
  } = $props();

  let phase = $state<"confirm" | "progress" | "ready" | "failed" | "uncloned">("confirm");
  let steps = $state<ProgressStep[]>([]);
  // Starts as the plan it was opened with; Locate clone replaces it.
  // svelte-ignore state_referenced_locally
  let located = $state<OpenPlan>(plan);
  let failure = $state<string | null>(null);
  let cloning = $state(false);
  let cloneError = $state<string | null>(null);

  /** Clone the repo into <root>/<org>/<repo>, then open the worktree next to it. */
  async function cloneHere() {
    if (cloning) return;
    cloning = true;
    cloneError = null;
    const r = await api.cloneRepo(repoId);
    cloning = false;
    if ("ok" in r) await confirm(located);
    else if (isFailure(r.error)) cloneError = r.error === "Exists" ? "Something is already at the clone folder; use Locate clone." : MESSAGES[r.error];
  }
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
    } else if (r.error === "NotCloned") {
      located = chosen;
      phase = "uncloned";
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

<div class="scrim" aria-hidden="true"></div>
<div class="open-flow" role="dialog" aria-modal="true" aria-label="Open worktree" data-phase={phase}>
  {#if phase === "confirm"}
    <OpenConfirm {plan} onconfirm={confirm} oncancel={onclose} />
  {:else if phase === "uncloned"}
    <LocateClone
      {repoId}
      {repoFullName}
      localPath={null}
      setRepoLocalPath={async (id, path) => {
        const r = await api.setRepoLocalPath(id, path);
        if (!("ok" in r)) throw new Error(r.error);
        return r.ok;
      }}
      onopen={() => void confirm(located)}
    />
    <div class="clone-here">
      <button type="button" class="primary" data-testid="clone-here" disabled={cloning} onclick={() => void cloneHere()}>{cloning ? "Cloning…" : "Clone it here"}</button>
      {#if cloning}<button type="button" onclick={() => void api.cancelCloneRepo(repoId)}>Cancel clone</button>{/if}
      <span class="muted">to {located.path.replace(/\.worktrees\/pr-\d+$/, "")}</span>
      {#if cloneError}<p role="alert">{cloneError}</p>{/if}
    </div>
    <button type="button" onclick={onclose}>Close</button>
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
  .scrim { position: fixed; inset: 0; background: var(--overlay); z-index: 60; }
  .open-flow {
    position: fixed;
    z-index: 61;
    top: 14%;
    left: 50%;
    transform: translateX(-50%);
    width: min(520px, calc(100vw - 32px));
    max-height: 80vh;
    overflow-y: auto;
    background: var(--surface);
    color: var(--text);
    border: 1px solid var(--border);
    border-radius: var(--r-2xl);
    box-shadow: var(--shadow-dialog);
    animation: flow-in var(--dur-base) var(--ease-out);
  }
  @keyframes flow-in { from { opacity: 0; transform: translateX(-50%) translateY(-6px); } }
  .clone-here { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s-2); margin: var(--s-2) 0; }
  .clone-here .primary { background: var(--primary); color: var(--on-primary); border: 0; border-radius: var(--r-md); height: 30px; padding: 0 var(--s-3); font-weight: 600; cursor: pointer; }
  .muted { color: var(--muted); font: var(--t-mono); }
</style>
