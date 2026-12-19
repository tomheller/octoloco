<script lang="ts">
  // N21: Settings controls for sound alerts, the reason filter and quiet
  // hours. Each change is stored at once through its typed setting command.
  import { onMount } from "svelte";
  import TimeField from "../ui/TimeField.svelte";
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
    ["BEHIND_BASE", "Behind base"],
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
  // The digest: one notification a day at this time, instead of one per PR.
  let digest = $state(false);
  let digestAt = $state("09:00");
  /** Which test just ran: shown as a short confirmation or a failure line. */
  let tested = $state<"" | "note" | "sound" | "failed">("");
  async function sendTest(withSound: boolean) {
    tested = "";
    try {
      await commands.sendTestNotification(withSound);
      tested = withSound ? "sound" : "note";
    } catch {
      tested = "failed";
    }
  }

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
    // Read apart from the rest: a failure here leaves the other controls alone.
    commands
      .getNotifyDigest()
      .then((d) => {
        if (!alive) return;
        digest = d.enabled;
        digestAt = toTime(d.at_min);
      })
      .catch(() => {});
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

  function saveDigest(enabled: boolean, at: string, undo: () => void) {
    return store(() => commands.setNotifyDigest({ enabled, at_min: toMin(at) }), undo);
  }

  function onDigest(e: Event) {
    const next = (e.currentTarget as HTMLInputElement).checked;
    digest = next;
    return saveDigest(next, digestAt, () => (digest = !next));
  }

  function onDigestTime(value: string) {
    if (!/^\d\d:\d\d$/.test(value)) return;
    const before = digestAt;
    digestAt = value;
    if (!digest) return;
    return saveDigest(true, value, () => (digestAt = before));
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

  function onTime(which: "start" | "end", value: string) {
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

<div class="notify" data-testid="settings-notify">
  <div class="srow">
    <div class="lab"><label for="n-sound" class="name">Sound alerts</label><p class="help">Play a short sound with each notification.</p></div>
    <div class="ctl">
      <button type="button" class="btn" data-testid="test-sound" onclick={() => sendTest(true)}>Play test sound</button>
      <input id="n-sound" class="switch" type="checkbox" checked={sound} onchange={onSound} />
    </div>
  </div>

  <div class="srow">
    <div class="lab">
      <span class="name">Try it</span>
      <p class="help" role="status" data-testid="test-result">{#if tested === "note"}Sent. If nothing appeared, check your system's notification settings for Octoloco.{:else if tested === "sound"}Sent with a sound. If you heard nothing, check the system volume and notification settings.{:else if tested === "failed"}The system would not show a notification. Check its notification settings for Octoloco.{:else}Sends a sample notification, even if notifications are switched off here.{/if}</p>
    </div>
    <div class="ctl"><button type="button" class="btn" data-testid="test-notification" onclick={() => sendTest(false)}>Send test notification</button></div>
  </div>

  <div class="srow stack">
    <div class="lab">
      <span class="name" id="n-reasons">Notify only for these reasons</span>
      <p class="help">None selected means every reason notifies.</p>
    </div>
    <fieldset class="reasons" data-testid="notify-reasons" aria-labelledby="n-reasons">
      {#each REASONS as [code, label] (code)}
        <label class="pill"><input type="checkbox" checked={reasons.includes(code)} onchange={(e) => onReason(code, e)} /><span>{label}</span></label>
      {/each}
    </fieldset>
  </div>

  <div class="srow" data-testid="notify-quiet">
    <div class="lab">
      <label for="n-quiet" class="name">Enable quiet hours</label>
      <p class="help">No notifications between these times, every day.</p>
    </div>
    <div class="ctl">
      <input id="n-quiet" class="switch" type="checkbox" checked={quiet} onchange={onQuiet} />
    </div>
    <div class="times wide">
      <span>From</span>
      <TimeField label="Quiet hours start" value={start} disabled={!quiet} onchange={(v) => onTime("start", v)} />
      <span>to</span>
      <TimeField label="Quiet hours end" value={end} disabled={!quiet} onchange={(v) => onTime("end", v)} />
    </div>
  </div>

  <div class="srow" data-testid="notify-digest">
    <div class="lab">
      <label for="n-digest" class="name">Daily digest</label>
      <p class="help">One notification a day listing the PRs that began to need you, instead of one for each. Quiet hours do not hold it back.</p>
    </div>
    <div class="ctl">
      <input id="n-digest" class="switch" type="checkbox" checked={digest} onchange={onDigest} />
    </div>
    <div class="times wide">
      <span>Send at</span>
      <TimeField label="Digest time" value={digestAt} disabled={!digest} onchange={onDigestTime} />
    </div>
  </div>

  {#if error}
    <div class="srow"><p class="msg error" role="alert">The notification settings could not be stored.</p></div>
  {/if}
</div>

<style>
  .notify { font: var(--t-body); color: var(--text); }
  .reasons { display: flex; flex-wrap: wrap; gap: var(--s-2); margin: 0; padding: 0; border: 0; }
  .pill { position: relative; display: inline-flex; }
  .pill input { position: absolute; inset: 0; opacity: 0; margin: 0; cursor: pointer; }
  .pill span {
    padding: 4px 12px;
    border: 1px solid var(--border-2);
    border-radius: var(--r-pill);
    color: var(--text-2);
    font: var(--t-chip);
    font-weight: 500;
    background: var(--surface);
  }
  .pill:hover span { background: var(--hover); }
  .pill:has(input:checked) span { background: var(--needs-bg); border-color: var(--needs); color: var(--needs-fg); }
  .pill:has(input:focus-visible) span { outline: 2px solid var(--needs); outline-offset: 1px; }
  .ctl { display: inline-flex; align-items: center; gap: var(--s-3); }
  .times { display: flex; align-items: center; gap: var(--s-2); color: var(--text-2); }
  .msg.error { color: var(--fail-fg); margin: 0; }
</style>
