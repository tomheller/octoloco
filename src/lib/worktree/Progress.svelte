<script lang="ts">
  // W9: live progress while a worktree is created. Steps arrive in order
  // (started, git lines, done). Esc cancels the creation and removes the
  // partial directory: oncancel receives that path and the parent runs the
  // cancel and cleanup command.
  type Step =
    | { kind: "started"; path: string }
    | { kind: "line"; text: string }
    | { kind: "done"; path: string };

  let {
    steps = [],
    oncancel = () => {},
  }: {
    steps?: Step[];
    oncancel?: (partialPath: string | null) => void;
  } = $props();

  const finished = $derived(steps.some((s) => s.kind === "done"));
  const partialPath = $derived(
    steps.find((s): s is Extract<Step, { kind: "started" }> => s.kind === "started")?.path ?? null,
  );

  function onkey(e: KeyboardEvent) {
    if (e.key !== "Escape" || finished) return;
    e.preventDefault();
    oncancel(partialPath);
  }
</script>

<svelte:window onkeydown={onkey} />

<section class="worktree-progress" aria-live="polite" aria-labelledby="worktree-progress-title">
  <h2 id="worktree-progress-title">{finished ? "Worktree ready" : "Creating worktree"}</h2>
  <ol data-testid="progress-steps">
    {#each steps as step, i (i)}
      <li data-kind={step.kind}>
        {#if step.kind === "started"}
          Creating <code>{step.path}</code>
        {:else if step.kind === "line"}
          <code>{step.text}</code>
        {:else}
          Done: <code>{step.path}</code>
        {/if}
      </li>
    {/each}
  </ol>
  {#if !finished}
    <p class="hint">Press Esc to cancel. The partial directory is removed.</p>
  {/if}
</section>
