<script lang="ts">
  // A keyboard hint (DESIGN.md §5 Kbd). `keys` is the label as written: "e", "⌘K", "g w".
  let { keys }: { keys: string } = $props();
</script>

<kbd>{keys}</kbd>

<style>
  kbd {
    display: inline-block;
    min-width: 16px;
    padding: 1px var(--s-1_5);
    border: 1px solid var(--border-2);
    border-radius: var(--r-xs);
    background: var(--kbd);
    color: var(--text-2);
    font: var(--t-mono);
    font-size: 10.5px;
    line-height: 1.5;
    text-align: center;
    white-space: nowrap;
  }
</style>
