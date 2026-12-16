<script lang="ts">
  // A time of day as two styled menus (hour, minute) in place of the browser's
  // time input. The value is "HH:MM", 24-hour; minutes come in steps of 5, plus
  // the current value when it is between steps.
  import Select from "./Select.svelte";

  let {
    value = $bindable("09:00"),
    label,
    disabled = false,
    onchange,
  }: { value?: string; label: string; disabled?: boolean; onchange?: (v: string) => void } = $props();

  const two = (n: number) => String(n).padStart(2, "0");
  const HOURS = Array.from({ length: 24 }, (_, h) => ({ value: two(h), label: two(h) }));
  const hour = $derived(/^\d\d:\d\d$/.test(value) ? value.slice(0, 2) : "09");
  const minute = $derived(/^\d\d:\d\d$/.test(value) ? value.slice(3) : "00");
  const minutes = $derived.by(() => {
    const list = Array.from({ length: 12 }, (_, i) => two(i * 5));
    if (!list.includes(minute)) list.push(minute);
    return list.sort().map((m) => ({ value: m, label: m }));
  });
  function set(h: string, m: string) {
    value = `${h}:${m}`;
    onchange?.(value);
  }
</script>

<span class="time" role="group" aria-label={label}>
  <Select label={`${label} hour`} options={HOURS} value={hour} {disabled} onchange={(h) => set(h, minute)} />
  <span class="colon" aria-hidden="true">:</span>
  <Select label={`${label} minute`} options={minutes} value={minute} {disabled} onchange={(m) => set(hour, m)} />
</span>

<style>
  .time { display: inline-flex; align-items: center; gap: var(--s-1); }
  .time :global(.trigger) { min-width: 64px; }
  .colon { color: var(--muted); }
</style>
