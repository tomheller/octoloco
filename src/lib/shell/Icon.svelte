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
    // Reason chips and row meta (U1; #73). Each reason has its own shape.
    eye: "M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12zM12 9a3 3 0 1 1 0 6a3 3 0 1 1 0-6",
    rereview: "M4 12a8 8 0 0 1 14-5.3M18 3v4h-4M20 12a8 8 0 0 1-14 5.3M6 21v-4h4",
    commit: "M12 8a4 4 0 1 1 0 8a4 4 0 1 1 0-8M2 12h6M16 12h6",
    reply: "M10 7L4 12l6 5M4 12h10a6 6 0 0 1 6 6",
    at: "M12 8a4 4 0 1 1 0 8a4 4 0 1 1 0-8M16 12v1.5a2.5 2.5 0 0 0 5 0V12a9 9 0 1 0-3.5 7.1",
    changes: "M12 3v18M3 12h6M15 12h6M5 6l3 3M16 15l3 3",
    xc: "M12 3a9 9 0 1 1 0 18a9 9 0 1 1 0-18M9 9l6 6M15 9l-6 6",
    conflict: "M6 3v12M18 9v12M6 15a6 6 0 0 0 6 6M18 9a6 6 0 0 0-6-6",
    thread: "M4 5h16v11H9l-5 4z",
    user: "M12 4a4 4 0 1 1 0 8a4 4 0 1 1 0-8M4 21a8 8 0 0 1 16 0",
    draft: "M12 3a9 9 0 1 1 0 18a9 9 0 1 1 0-18",
    none: "M8 12h.01M12 12h.01M16 12h.01",
    dash: "M7 12h10",
    plus: "M12 5v14M5 12h14",
    chevron: "M9 6l6 6-6 6",
    chevdown: "M6 9l6 6 6-6",
    bot: "M12 8V4H8M5 8h14a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-8a2 2 0 0 1 2-2zM2 14h2M20 14h2M15 13v2M9 13v2",
    behind: "M12 4v15M6 13l6 6 6-6",
    open: "M14 4h6v6M20 4l-9 9M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5",
    worktree: "M6 3v12M6 15a3 3 0 1 0 0 6a3 3 0 1 0 0-6M18 3a3 3 0 1 0 0 6a3 3 0 1 0 0-6M18 9a9 9 0 0 1-9 9",
    command: "M9 6a3 3 0 1 0-3 3h12a3 3 0 1 0-3-3v12a3 3 0 1 0 3-3H6a3 3 0 1 0 3 3z",
    merged: "M6 3a3 3 0 1 0 0 6a3 3 0 1 0 0-6M6 9v12M18 9a3 3 0 1 0 0 6a3 3 0 1 0 0-6M18 15a9 9 0 0 1-9-6",
    closed: "M12 3a9 9 0 1 1 0 18a9 9 0 1 1 0-18M9 9l6 6M15 9l-6 6",
    clock: "M12 3a9 9 0 1 1 0 18a9 9 0 1 1 0-18M12 7v5l3 2",
    folder: "M3 6a1 1 0 0 1 1-1h5l2 2h9a1 1 0 0 1 1 1v10a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1z",
    trash: "M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v6M14 11v6",
    arrow: "M5 12h14M13 6l6 6-6 6",
    x: "M6 6l12 12M18 6L6 18",
    code: "M8 7l-5 5 5 5M16 7l5 5-5 5",
    terminal: "M4 5h16a1 1 0 0 1 1 1v12a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V6a1 1 0 0 1 1-1zM7 10l3 2-3 2M12 15h5",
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
