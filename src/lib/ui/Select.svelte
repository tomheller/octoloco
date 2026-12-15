<script lang="ts">
  // A styled single-choice menu in place of the browser's <select>: a button
  // that shows the choice and a listbox that opens under it (or above, near the
  // window's bottom). Keyboard: arrows, Home/End, Enter/Space, Escape, and
  // typing the first letter of an option.
  let {
    value = $bindable(""),
    options,
    label,
    id,
    disabled = false,
    onchange,
  }: {
    value?: string;
    options: ReadonlyArray<{ value: string; label: string }>;
    label: string;
    id?: string;
    disabled?: boolean;
    onchange?: (value: string) => void;
  } = $props();

  const uid = Math.random().toString(36).slice(2, 8);
  let open = $state(false);
  let active = $state(0);
  let btn = $state<HTMLButtonElement>();
  let pos = $state({ left: 0, top: 0, minWidth: 0, up: false });

  const current = $derived(options.find((o) => o.value === value));

  function show() {
    if (disabled || !btn) return;
    const r = btn.getBoundingClientRect();
    const room = window.innerHeight - r.bottom;
    const need = Math.min(options.length, 8) * 32 + 12;
    pos = { left: r.left, top: room < need && r.top > room ? r.top : r.bottom, minWidth: r.width, up: room < need && r.top > room };
    active = Math.max(0, options.findIndex((o) => o.value === value));
    open = true;
  }
  function choose(v: string) {
    open = false;
    if (v !== value) {
      value = v;
      onchange?.(v);
    }
    btn?.focus();
  }
  function onkeydown(e: KeyboardEvent) {
    if (disabled) return;
    const n = options.length;
    if (!open) {
      if (["ArrowDown", "ArrowUp", "Enter", " "].includes(e.key)) {
        e.preventDefault();
        show();
      }
      return;
    }
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      open = false;
    } else if (e.key === "ArrowDown") {
      e.preventDefault();
      active = (active + 1) % n;
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      active = (active - 1 + n) % n;
    } else if (e.key === "Home") {
      e.preventDefault();
      active = 0;
    } else if (e.key === "End") {
      e.preventDefault();
      active = n - 1;
    } else if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      choose(options[active].value);
    } else if (e.key === "Tab") {
      open = false;
    } else if (e.key.length === 1) {
      const i = options.findIndex((o, k) => k > active && o.label.toLowerCase().startsWith(e.key.toLowerCase()));
      const j = i >= 0 ? i : options.findIndex((o) => o.label.toLowerCase().startsWith(e.key.toLowerCase()));
      if (j >= 0) active = j;
    }
  }
  function outside(e: PointerEvent) {
    if (open && !(e.target as Element).closest?.(`[data-select="${uid}"]`)) open = false;
  }
</script>

<svelte:window onpointerdown={outside} onresize={() => (open = false)} />

<span class="select" data-select={uid}>
  <button
    bind:this={btn}
    {id}
    type="button"
    class="trigger"
    role="combobox"
    aria-haspopup="listbox"
    aria-expanded={open}
    aria-controls={`lb-${uid}`}
    aria-activedescendant={open ? `lb-${uid}-${active}` : undefined}
    aria-label={label}
    {disabled}
    onclick={() => (open ? (open = false) : show())}
    {onkeydown}
  >
    <span class="val">{current?.label ?? ""}</span>
    <svg viewBox="0 0 16 16" width="12" height="12" aria-hidden="true"><path d="M4 6l4 4 4-4" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" /></svg>
  </button>
  {#if open}
    <ul
      id={`lb-${uid}`}
      class="list"
      role="listbox"
      aria-label={label}
      style:left="{pos.left}px"
      style:top={pos.up ? undefined : `${pos.top + 4}px`}
      style:bottom={pos.up ? `${window.innerHeight - pos.top + 4}px` : undefined}
      style:min-width="{pos.minWidth}px"
    >
      {#each options as o, i (o.value)}
        <!-- Keyboard use goes through the trigger (aria-activedescendant). -->
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <li
          id={`lb-${uid}-${i}`}
          role="option"
          aria-selected={o.value === value}
          data-value={o.value}
          class:active={i === active}
          class:chosen={o.value === value}
          onpointerenter={() => (active = i)}
          onclick={() => choose(o.value)}
        >
          <span>{o.label}</span>
          {#if o.value === value}<svg viewBox="0 0 16 16" width="12" height="12" aria-hidden="true"><path d="M3.5 8.5l3 3 6-7" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" /></svg>{/if}
        </li>
      {/each}
    </ul>
  {/if}
</span>

<style>
  .select { display: inline-flex; }
  .trigger {
    display: inline-flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--s-2);
    min-width: 96px;
    height: 32px;
    padding: 0 var(--s-2) 0 var(--s-3);
    border: 1px solid var(--border-2);
    border-radius: var(--r-md);
    background: var(--surface);
    color: var(--text);
    font: var(--t-body);
    cursor: pointer;
  }
  .trigger:hover:not(:disabled) { background: var(--hover); }
  .trigger[aria-expanded="true"] { border-color: var(--needs); }
  .trigger:disabled { opacity: 0.6; cursor: default; }
  .trigger svg { color: var(--muted); flex: none; }
  .list {
    position: fixed;
    z-index: 60;
    margin: 0;
    padding: var(--s-1);
    list-style: none;
    max-height: 280px;
    overflow: auto;
    border: 1px solid var(--border-2);
    border-radius: var(--r-md);
    background: var(--surface);
    box-shadow: var(--shadow-pop);
    font: var(--t-body);
  }
  li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--s-3);
    padding: 0 var(--s-2);
    height: 30px;
    border-radius: var(--r-sm);
    color: var(--text);
    cursor: pointer;
    white-space: nowrap;
  }
  li.active { background: var(--hover); }
  li.chosen { font-weight: 600; }
  li svg { color: var(--needs); }
</style>
