<script lang="ts">
  // The "About & updates" rows: the version, a manual check, and the switch
  // for automatic checks. Rows use the Settings screen's shared row styles.
  import { onMount } from "svelte";
  import { openExternal as defaultOpen, type OpenUrl } from "../opener";
  import { reportUrl } from "./report";
  import { releaseUrl, type Updater } from "./updater";

  let { updater, formatTime = (ms: number) => new Date(ms).toLocaleString(), openUrl = defaultOpen }: { updater: Updater; formatTime?: (ms: number) => string; openUrl?: OpenUrl } = $props();
  // The updater is fixed for the card's lifetime.
  // svelte-ignore state_referenced_locally
  const st = updater.state;
  // svelte-ignore state_referenced_locally
  const last = updater.lastChecked;
  // svelte-ignore state_referenced_locally
  const result = updater.manualResult;

  let version = $state("");
  let auto = $state(true);
  let error = $state(false);

  onMount(() => {
    void updater.api.version().then((v) => (version = v)).catch(() => {});
    void updater.api.getChecks().then((v) => (auto = v)).catch(() => {});
  });

  async function onAuto(e: Event) {
    const next = (e.currentTarget as HTMLInputElement).checked;
    auto = next;
    error = false;
    const r = await updater.api.setChecks(next).catch(() => ({ err: "Unknown" as const }));
    if ("err" in r) {
      auto = !next;
      error = true;
    }
  }

  const checking = $derived($st.kind === "checking");
  const status = $derived.by(() => {
    if ($st.kind === "checking") return "Checking…";
    if ($st.kind === "available") return `Version ${$st.info.version} is available.`;
    if ($st.kind === "installing") return `Installing ${$st.info.version}…`;
    if ($st.kind === "ready") return `Version ${$st.info.version} is installed; restart to use it.`;
    if ($st.kind === "failed") return `Version ${$st.info.version} could not be installed here.`;
    if ($result === "current") return "You are on the latest version.";
    if ($result === "failed") return "Could not reach the release feed. Try again later.";
    return $last === null ? "Not checked yet this session." : `Last checked ${formatTime($last)}.`;
  });
</script>

<div class="about" data-testid="settings-updates">
  <div class="srow">
    <div class="lab">
      <span class="name">Octoloco {version}</span>
      <p class="help" role="status" data-testid="update-status">{status}</p>
    </div>
    <div class="ctl">
      <button type="button" class="btn" disabled={checking || $st.kind === "installing"} onclick={() => updater.checkNow()}>Check for updates</button>
    </div>
  </div>
  <div class="srow">
    <div class="lab"><label for="u-auto" class="name">Check automatically</label><p class="help">Look for a new version at start and once a day. Nothing downloads until you choose Install.</p></div>
    <div class="ctl"><input id="u-auto" class="switch" type="checkbox" checked={auto} onchange={onAuto} /></div>
    {#if error}<span class="msg error wide" role="alert">The setting could not be stored.</span>{/if}
  </div>
  <div class="srow">
    <div class="lab"><span class="name">Release notes</span><p class="help">What changed in each version.</p></div>
    <div class="ctl"><button type="button" class="btn" onclick={() => openUrl(version ? releaseUrl(version) : "https://github.com/tomheller/octoloco/releases")}>Open on GitHub</button></div>
  </div>
  <div class="srow">
    <div class="lab"><span class="name">Report an issue</span><p class="help">Opens a GitHub form with your version and system filled in. Nothing else is added; you see it all before sending.</p></div>
    <div class="ctl"><button type="button" class="btn" onclick={() => openUrl(reportUrl(version, navigator.userAgent))}>Report an issue</button></div>
  </div>
</div>

<style>
  .msg.error { color: var(--fail-fg); margin: 0; }
</style>
