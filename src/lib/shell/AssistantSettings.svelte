<script lang="ts">
  // Settings > AI assistants (U82): the switch for the MCP server, and what an
  // MCP client needs to start it. The app has no AI of its own.
  import { onMount } from "svelte";
  import type { Api } from "../api";
  import type { AssistantSetup } from "../bindings";

  let { api }: { api: Pick<Api, "assistantSetup" | "setAssistantEnabled"> } = $props();

  let setup = $state<AssistantSetup | null>(null);
  let problem = $state<"load" | "save" | null>(null);
  let copied = $state<"" | "ok" | "failed">("");

  onMount(() => {
    void api.assistantSetup().then((r) => ("ok" in r ? (setup = r.ok) : (problem = "load")));
  });

  async function toggle(e: Event) {
    if (!setup) return;
    const on = (e.currentTarget as HTMLInputElement).checked;
    setup.enabled = on;
    problem = null;
    const r = await api.setAssistantEnabled(on);
    if ("ok" in r) return;
    setup.enabled = !on;
    problem = "save";
  }
  async function copy() {
    if (!setup) return;
    try {
      await navigator.clipboard.writeText(setup.config);
      copied = "ok";
    } catch {
      copied = "failed";
    }
  }
</script>

<div class="srow" data-testid="settings-assistants">
  <div class="lab">
    <label class="name" for="assistant-on">Let an assistant read and stage comments</label>
    <p class="help">Any assistant on this machine that you connect can then read the pull requests in Octoloco and their code, and that goes to whoever runs the assistant. It never sees your private notes or unsent comments, and it cannot send anything to GitHub.</p>
  </div>
  <div class="ctl"><input id="assistant-on" class="switch" type="checkbox" checked={setup?.enabled ?? false} disabled={!setup} onchange={toggle} /></div>
  {#if problem}<span class="msg error wide" role="alert">{problem === "load" ? "This setting could not be read." : "This setting could not be stored."}</span>{/if}
</div>
{#if setup?.enabled}
  <div class="srow stack">
    <div class="lab">
      <span class="name">Connect your assistant</span>
      <p class="help">Add Octoloco to its MCP servers. Most assistants take this JSON. Where yours asks for a command, it is the path in there with the argument <code>mcp</code>.</p>
    </div>
    <pre data-testid="assistant-config">{setup.config}</pre>
    <div class="acts">
      <button type="button" class="btn" data-testid="assistant-copy" onclick={copy}>Copy</button>
      {#if copied === "ok"}<span class="msg" role="status">Copied.</span>{:else if copied === "failed"}<span class="msg error" role="alert">Could not copy. Select the text above instead.</span>{/if}
    </div>
  </div>
  <div class="srow stack">
    <div class="lab">
      <span class="name">Then ask it for a first read</span>
      <p class="help">For example: "Review acme/api#42 with Octoloco and stage your comments." They show up in the review view, where you add each one to your review, change it or delete it.</p>
    </div>
  </div>
{/if}

<style>
  pre { margin: 0; padding: var(--s-2) var(--s-3); border: 1px solid var(--border); border-radius: var(--r-md); background: var(--bg); font: var(--t-mono); white-space: pre-wrap; overflow-wrap: anywhere; }
  code { padding: 0 var(--s-1); border-radius: var(--r-xs); background: var(--neutral-bg); color: var(--neutral-fg); font: var(--t-mono); }
  .acts { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s-2); }
  .msg.error { color: var(--fail-fg); }
</style>
