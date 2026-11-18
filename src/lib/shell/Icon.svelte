<script lang="ts">
  // 24-grid stroke icons (DESIGN.md §3), shapes from design/canvas.
  const PATHS: Record<string, string> = {
    mark: "M12 3.5a8.5 8.5 0 1 1 0 17a8.5 8.5 0 1 1 0-17M8.2 12.3l2.6 2.6 5-5.2",
    search: "M11 4a7 7 0 1 1 0 14a7 7 0 1 1 0-14M20 20l-3.5-3.5",
    inbox: "M3 13l3-8h12l3 8v6a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1zM3 13h5l1.5 3h5L16 13h5",
    pin: "M12 16v6M8.5 3h7l-1 6 4 4v3h-13v-3l4-4z",
    snooze: "M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5z",
    pend: "M12 3a9 9 0 1 1 0 18a9 9 0 1 1 0-18M12 3v18",
    check: "M5 12.5l4.5 4.5L19 7.5",
    users: "M9 4.5a3.5 3.5 0 1 1 0 7a3.5 3.5 0 1 1 0-7M2.5 20a6.5 6.5 0 0 1 13 0M16 4.5a3.5 3.5 0 0 1 0 7M18 13.5a6.5 6.5 0 0 1 3.5 6.5",
    gear: "M12 9a3 3 0 1 1 0 6a3 3 0 1 1 0-6M12 2v3M12 19v3M2 12h3M19 12h3M4.9 4.9l2.1 2.1M17 17l2.1 2.1M4.9 19.1L7 17M17 7l2.1-2.1",
    cc: "M12 3a9 9 0 1 1 0 18a9 9 0 1 1 0-18M8 12.5l2.7 2.7L16 9.5",
    sync: "M20 11a8 8 0 0 0-14.5-4.5L4 8M4 3v5h5M4 13a8 8 0 0 0 14.5 4.5L20 16M20 21v-5h-5",
    offline:
      "M2 8.8a15 15 0 0 1 4.2-2.6M9.8 5.2A15 15 0 0 1 22 8.8M5 12.5a10 10 0 0 1 4-2.2M15 10.8a10 10 0 0 1 4 1.7M8.5 16a5 5 0 0 1 7 0M12 20h.01M3 3l18 18",
    gauge: "M4 18a8 8 0 1 1 16 0M12 18l4-5",
    key: "M8 11a4 4 0 1 1 0 8a4 4 0 1 1 0-8M11 12l9-9M17 6l3 3",
    warn: "M12 3l10 18H2zM12 10v5M12 18h.01",
    sun: "M12 8a4 4 0 1 1 0 8a4 4 0 1 1 0-8M12 2v2M12 20v2M2 12h2M20 12h2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4",
    moon: "M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5z",
    monitor: "M3 5h18v11H3zM8 20h8M12 16v4",
  };

  let { name, size = 15 }: { name: string; size?: number } = $props();
</script>

<svg
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill="none"
  stroke="currentColor"
  stroke-width="1.8"
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"
>
  <path d={PATHS[name] ?? ""} />
</svg>
