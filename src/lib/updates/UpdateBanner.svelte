<script lang="ts">
  // A quiet strip under the title bar when a newer version exists. It never
  // downloads by itself: Install is a button, and so is Restart.
  import { openExternal as defaultOpen, type OpenUrl } from "../opener";
  import { releaseUrl, type Updater } from "./updater";

  let { updater, openUrl = defaultOpen }: { updater: Updater; openUrl?: OpenUrl } = $props();
  // The updater is fixed for the banner's lifetime.
  // svelte-ignore state_referenced_locally
  const st = updater.state;
  // svelte-ignore state_referenced_locally
  const dismissed = updater.dismissed;

  const version = $derived("info" in $st ? $st.info.version : "");
  const hidden = $derived(($st.kind === "available" || $st.kind === "failed") && $dismissed === version);
  const show = $derived(($st.kind === "available" || $st.kind === "installing" || $st.kind === "ready" || $st.kind === "failed") && !hidden);
</script>

{#if show}
  <div class="banner" class:bad={$st.kind === "failed"} role="status" data-testid="update-banner">
    <span class="msg">
      {#if $st.kind === "available"}
        Octoloco {version} is available.
      {:else if $st.kind === "installing"}
        Downloading and installing {version}…
      {:else if $st.kind === "ready"}
        Version {version} is installed. Restart to use it.
      {:else if $st.kind === "failed"}
        {$st.code === "BadSignature" ? `The download for ${version} could not be verified, so nothing was installed.` : `Version ${version} could not be installed here.`}
      {/if}
    </span>
    <span class="actions">
      {#if $st.kind === "available" || $st.kind === "failed"}
        <button type="button" class="btn" onclick={() => openUrl(releaseUrl(version))}>{$st.kind === "failed" ? "Download from GitHub" : "What's new"}</button>
        {#if $st.kind === "available" || $st.code !== "BadSignature"}
          <button type="button" class="btn primary" onclick={() => updater.install()}>{$st.kind === "failed" ? "Try again" : "Install update"}</button>
        {/if}
        <button type="button" class="btn" onclick={() => updater.dismiss()}>Later</button>
      {:else if $st.kind === "ready"}
        <button type="button" class="btn primary" onclick={() => updater.restart()}>Restart now</button>
      {/if}
    </span>
  </div>
{/if}

<style>
  .banner {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--s-3);
    padding: var(--s-2) var(--s-4);
    background: var(--needs-bg);
    color: var(--needs-fg);
    border-bottom: 1px solid var(--border);
    font: var(--t-body);
  }
  .banner.bad { background: var(--fail-bg); color: var(--fail-fg); }
  .msg { font-weight: 600; }
  .actions { display: flex; gap: var(--s-2); flex: none; }
</style>
