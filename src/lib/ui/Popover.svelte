<script lang="ts">
  // A small floating panel anchored to an element (Snooze, Worktree, Locate
  // clone). Closes on Esc and on a press outside it; the anchor's own presses
  // do not count as outside, so a toggle button can close it itself.
  import type { Snippet } from "svelte";

  let {
    anchor,
    placement = "bottom-end",
    label,
    onclose,
    children,
  }: {
    anchor: HTMLElement | null | undefined;
    placement?: "bottom-start" | "bottom-end";
    label: string;
    onclose: () => void;
    children: Snippet;
  } = $props();

  let el: HTMLElement | undefined = $state();
  let top = $state(0);
  let left = $state(0);

  $effect(() => {
    if (!anchor || !el) return;
    const a = anchor.getBoundingClientRect();
    top = a.bottom + 6;
    left = placement === "bottom-end" ? Math.max(8, a.right - el.offsetWidth) : a.left;
  });

  $effect(() => {
    const onkey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        onclose();
      }
    };
    const onpress = (e: PointerEvent) => {
      const t = e.target as Node;
      if (el?.contains(t) || anchor?.contains(t)) return;
      onclose();
    };
    window.addEventListener("keydown", onkey, true);
    window.addEventListener("pointerdown", onpress, true);
    return () => {
      window.removeEventListener("keydown", onkey, true);
      window.removeEventListener("pointerdown", onpress, true);
    };
  });
</script>

<div bind:this={el} class="pop" role="dialog" aria-label={label} style:top="{top}px" style:left="{left}px">
  {@render children()}
</div>

<style>
  .pop {
    position: fixed;
    z-index: 50;
    min-width: 200px;
    padding: var(--s-2);
    border: 1px solid var(--border);
    border-radius: var(--r-xl);
    background: var(--surface);
    box-shadow: var(--shadow-pop);
    animation: pop-in var(--dur-base) var(--ease-out);
  }
  @keyframes pop-in {
    from { opacity: 0; transform: translateY(-4px); }
  }
</style>
