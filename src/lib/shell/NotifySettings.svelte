<script lang="ts">
  // N21: Settings controls for sound alerts, the reason filter and quiet
  // hours. Each change is stored at once through its typed setting command.
  import { onMount } from "svelte";
  import { commands, type QuietHours } from "../bindings";

  const REASONS: ReadonlyArray<[string, string]> = [
    ["REVIEW_REQUESTED", "Review requested"],
    ["RE_REVIEW_REQUESTED", "Re-review requested"],
    ["CHANGES_REQUESTED", "Changes requested"],
    ["CI_FAILING", "CI failing"],
    ["MERGE_CONFLICT", "Merge conflict"],
    ["NEW_COMMITS_SINCE_MY_REVIEW", "New commits since my review"],
    ["NEW_REPLIES_IN_MY_THREADS", "New replies in my threads"],
    ["UNRESOLVED_THREADS", "Unresolved threads"],
    ["READY_TO_MERGE", "Ready to merge"],
    ["DRAFT", "Draft"],
    ["CI_PENDING", "CI pending"],
    ["AWAITING_REVIEWERS", "Awaiting reviewers"],
    ["AWAITING_AUTHOR", "Awaiting author"],
    ["MENTIONED", "Mentioned"],
  ];

  let sound = $state(false);
  let reasons = $state<string[]>([]);
  let quiet = $state(false);
  let start = $state("22:00");
  let end = $state("07:00");
  let error = $state(false);

  const toTime = (min: number) =>
    `${String(Math.floor(min / 60)).padStart(2, "0")}:${String(min % 60).padStart(2, "0")}`;
  const toMin = (t: string) => {
    const [h, m] = t.split(":").map(Number);
    return h * 60 + m;
  };

  onMount(() => {
    let alive = true;
    Promise.all([commands.getSoundAlerts(), commands.getNotifyReasons(), commands.getQuietHours()])
      .then(([s, r, q]) => {
        if (!alive) return;
        sound = s;
        reasons = r;
        if (q) {
          quiet = true;
          start = toTime(q.start_min);
          end = toTime(q.end_min);
        }
      })
      .catch(() => {
        if (alive) error = true;
      });
    return () => {
      alive = false;
    };
  });

  async function store(f: () => Promise<unknown>, undo: () => void) {
    error = false;
    try {
      await f();
    } catch {
      undo();
      error = true;
    }
  }

  function onSound(e: Event) {
    const next = (e.currentTarget as HTMLInputElement).checked;
    sound = next;
    return store(() => commands.setSoundAlerts(next), () => (sound = !next));
  }

  function onReason(code: string, e: Event) {
    const before = reasons;
    const on = (e.currentTarget as HTMLInputElement).checked;
    const next = REASONS.map(([c]) => c).filter((c) => (c === code ? on : before.includes(c)));
    reasons = next;
    return store(() => commands.setNotifyReasons(next), () => (reasons = before));
  }

  function saveQuiet(enabled: boolean, s: string, en: string, undo: () => void) {
    const value: QuietHours | null = enabled ? { start_min: toMin(s), end_min: toMin(en) } : null;
    return store(() => commands.setQuietHours(value), undo);
  }

  function onQuiet(e: Event) {
    const next = (e.currentTarget as HTMLInputElement).checked;
    quiet = next;
    return saveQuiet(next, start, end, () => (quiet = !next));
  }

  function onTime(which: "start" | "end", e: Event) {
    const value = (e.currentTarget as HTMLInputElement).value;
    if (!/^\d\d:\d\d$/.test(value)) return;
    const [ps, pe] = [start, end];
    if (which === "start") start = value;
    else end = value;
    if (!quiet) return;
    return saveQuiet(true, start, end, () => {
      start = ps;
      end = pe;
    });
  }
</script>

<section class="notify" aria-labelledby="notify-title" data-testid="settings-notify">
  <h2 id="notify-title">Notification controls</h2>

  <label class="row"><input type="checkbox" checked={sound} onchange={onSound} /> Sound alerts</label>

  <fieldset data-testid="notify-reasons">
    <legend>Notify only for these reasons (none checked means every reason)</legend>
    {#each REASONS as [code, label] (code)}
      <label class="row"><input type="checkbox" checked={reasons.includes(code)} onchange={(e) => onReason(code, e)} /> {label}</label>
    {/each}
  </fieldset>

  <fieldset data-testid="notify-quiet">
    <legend>Quiet hours</legend>
    <label class="row"><input type="checkbox" checked={quiet} onchange={onQuiet} /> Enable quiet hours</label>
    <label class="time">Quiet hours start<input type="time" value={start} onchange={(e) => onTime("start", e)} /></label>
    <label class="time">Quiet hours end<input type="time" value={end} onchange={(e) => onTime("end", e)} /></label>
  </fieldset>

  {#if error}
    <p class="msg error" role="alert">The notification settings could not be stored.</p>
  {/if}
</section>

<style>
  .notify { font: var(--t-body); color: var(--text); }
  h2 { font: var(--t-heading); margin: 0 0 var(--s-3); }
  fieldset { margin: var(--s-3) 0; padding: var(--s-3) var(--s-4); border: 1px solid var(--border); border-radius: var(--r-md); }
  legend { font: var(--t-chip); font-weight: 500; color: var(--text-2); padding: 0 var(--s-1); }
  [data-testid="notify-reasons"] { display: grid; grid-template-columns: repeat(auto-fill, minmax(190px, 1fr)); gap: var(--s-1) var(--s-3); }
  [data-testid="notify-reasons"] legend { grid-column: 1 / -1; }
  .row { display: flex; align-items: center; gap: var(--s-1_5); }
  .time { display: flex; flex-direction: column; gap: var(--s-1); color: var(--text-2); margin-top: var(--s-2); font-weight: 500; }
  .time input { height: 32px; width: 140px; padding: 0 var(--s-2); border: 1px solid var(--border-2); border-radius: var(--r-md); background: var(--surface); color: var(--text); font: var(--t-body); }
  .msg.error { color: var(--fail-fg); }
</style>
