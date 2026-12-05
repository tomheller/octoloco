<script lang="ts">
  // The page's root: the tray popover window loads index.html?view=tray (N9) and
  // shows the tray view; every other load is the app.
  import App from "./App.svelte";
  import TrayPopover from "./lib/tray/TrayPopover.svelte";
  import { tauriApi, type Api } from "./lib/api";
  import { focusMainWindow } from "./lib/tray/focusMain";

  let {
    search = window.location.search,
    focusMain = focusMainWindow,
    ...appProps
  }: { search?: string; focusMain?: () => void | Promise<void>; api?: Api } & Record<string, unknown> = $props();

  const tray = $derived(new URLSearchParams(search).get("view") === "tray");
</script>

{#if tray}
  <TrayPopover api={(appProps.api as Api | undefined) ?? tauriApi} {focusMain} />
{:else}
  <App {...appProps} />
{/if}
