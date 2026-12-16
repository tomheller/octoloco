<script lang="ts">
  // A date and time: a styled day menu (today and the next 60 days) and a time
  // field. The value is "YYYY-MM-DDTHH:MM" in local time, or "" until a day is
  // picked.
  import Select from "./Select.svelte";
  import TimeField from "./TimeField.svelte";

  let {
    value = $bindable(""),
    label,
    from = Date.now(),
    disabled = false,
  }: { value?: string; label: string; from?: number; disabled?: boolean } = $props();

  const two = (n: number) => String(n).padStart(2, "0");
  const key = (d: Date) => `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}`;
  const days = $derived.by(() => {
    const out = [{ value: "", label: "Pick a day" }];
    const base = new Date(from);
    for (let i = 0; i <= 60; i++) {
      const d = new Date(base.getFullYear(), base.getMonth(), base.getDate() + i);
      const name = i === 0 ? "Today" : i === 1 ? "Tomorrow" : d.toLocaleDateString(undefined, { weekday: "short", day: "numeric", month: "short" });
      out.push({ value: key(d), label: name });
    }
    return out;
  });
  const day = $derived(value.slice(0, 10));
  const time = $derived(value.length === 16 ? value.slice(11) : "09:00");
  let lastTime = $state("09:00");
  $effect(() => {
    if (value.length === 16) lastTime = value.slice(11);
  });
</script>

<span class="dt" role="group" aria-label={label}>
  <Select label={`${label} day`} options={days} value={day} {disabled} onchange={(d) => (value = d === "" ? "" : `${d}T${time || lastTime}`)} />
  <TimeField label={`${label} time`} value={time} disabled={disabled || day === ""} onchange={(t) => { if (day !== "") value = `${day}T${t}`; }} />
</span>

<style>
  .dt { display: inline-flex; align-items: center; gap: var(--s-2); flex-wrap: wrap; }
</style>
