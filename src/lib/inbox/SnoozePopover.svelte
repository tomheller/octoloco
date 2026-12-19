<script lang="ts">
  // The snooze picker anchored to a row (DESIGN.md "Snooze (s)"): keys 1-5 pick
  // a preset, Enter repeats the last used, Esc closes. Custom reveals a date
  // and time. It only chooses; the caller snoozes.
  import Popover from "../ui/Popover.svelte";
  import Kbd from "../ui/Kbd.svelte";
  import { DEFAULT_SNOOZE, customUntil, snoozeOptions, snoozeUntil, type SnoozeId } from "./snooze";

  let {
    anchor,
    now,
    last = DEFAULT_SNOOZE,
    onpick,
    onclose,
  }: {
    anchor: HTMLElement | null | undefined;
    now: number;
    /** The preset Enter repeats. */
    last?: SnoozeId;
    onpick: (untilIso: string, id: SnoozeId) => void;
    onclose: () => void;
  } = $props();

  const options = $derived(snoozeOptions(now));
  let customOpen = $state(false);
  let customAt = $state("");
  const customIso = $derived(customUntil(customAt, now));

  function choose(id: SnoozeId) {
    if (id === "custom") {
      customOpen = true;
      return;
    }
    const until = snoozeUntil(id, now);
    if (until) onpick(until, id);
  }

  $effect(() => {
    const onkey = (e: KeyboardEvent) => {
      if (customOpen || e.metaKey || e.ctrlKey || e.altKey) return;
      const hit = options.find((o) => o.key === e.key);
      if (hit) {
        e.preventDefault();
        e.stopPropagation();
        choose(hit.id);
      } else if (e.key === "Enter") {
        // A focused option takes its own Enter; only a bare Enter repeats the last.
        if (e.target instanceof HTMLElement && e.target.closest("[data-snooze]")) return;
        e.preventDefault();
        e.stopPropagation();
        choose(last);
      }
    };
    window.addEventListener("keydown", onkey, true);
    return () => window.removeEventListener("keydown", onkey, true);
  });
</script>

<Popover {anchor} label="Snooze" {onclose}>
  <div class="snooze" data-testid="snooze-popover">
    <div class="title">Snooze until</div>
    {#each options as o (o.id)}
      <button type="button" class="opt" class:last={o.id === last} data-snooze={o.id} onclick={() => choose(o.id)}>
        <span>{o.label}</span>
        {#if o.hint}<span class="hint">{o.hint}</span>{/if}
        <Kbd keys={o.key} />
      </button>
    {/each}
    {#if customOpen}
      <div class="custom">
        <input type="datetime-local" aria-label="Snooze until" bind:value={customAt} />
        <button type="button" class="go" disabled={customIso === null} onclick={() => customIso && onpick(customIso, "custom")}>Snooze</button>
      </div>
    {/if}
    <div class="foot"><Kbd keys="↵" /> repeats {options.find((o) => o.id === last)?.label ?? ""}</div>
  </div>
</Popover>

<style>
  .snooze {
    display: flex;
    flex-direction: column;
    gap: var(--s-0_5);
    min-width: 240px;
  }
  .title {
    padding: var(--s-1) var(--s-2) var(--s-1_5);
    font: var(--t-label);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--muted);
  }
  .opt {
    display: flex;
    align-items: center;
    gap: var(--s-2);
    height: 30px;
    padding: 0 var(--s-2);
    border: 0;
    border-radius: var(--r-md);
    background: transparent;
    color: var(--text);
    font: var(--t-body);
    text-align: left;
    cursor: pointer;
  }
  .opt:hover {
    background: var(--hover);
  }
  .opt.last {
    font-weight: 600;
  }
  .opt .hint {
    color: var(--muted);
    font: var(--t-mono);
  }
  .opt :global(kbd) {
    margin-left: auto;
  }
  .custom {
    display: flex;
    gap: var(--s-2);
    padding: var(--s-1_5) var(--s-2);
  }
  .custom input {
    flex: 1;
    min-width: 0;
    height: 28px;
    padding: 0 var(--s-2);
    border: 1px solid var(--border-2);
    border-radius: var(--r-md);
    background: var(--surface);
    color: var(--text);
    font: var(--t-body);
  }
  .go {
    height: 28px;
    padding: 0 var(--s-3);
    border: 0;
    border-radius: var(--r-md);
    background: var(--primary);
    color: var(--on-primary);
    font: var(--t-chip);
    cursor: pointer;
  }
  .go:disabled {
    opacity: 0.5;
    cursor: default;
  }
  .foot {
    display: flex;
    align-items: center;
    gap: var(--s-1_5);
    padding: var(--s-1_5) var(--s-2) var(--s-1);
    border-top: 1px solid var(--border);
    margin-top: var(--s-1);
    color: var(--muted);
    font: var(--t-chip);
    font-weight: 400;
  }
</style>
