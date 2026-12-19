<script lang="ts">
  // Settings > Claude Code review: what "Open in Claude" prefills in a new
  // Claude desktop session. The built-in choice is /code-review with the PR's
  // url; a custom prompt (optionally naming your own review agent) replaces it.
  // Each change is stored at once, locally; nothing is sent anywhere.
  import {
    EXAMPLE_AGENT,
    EXAMPLE_TEMPLATE,
    PLACEHOLDERS,
    formatRepoPrompts,
    loadReviewConfig,
    parseRepoPrompts,
    renderPrompt,
    saveReviewConfig,
    type ReviewConfig,
    type ReviewMode,
  } from "../claude/review";

  let config = $state<ReviewConfig>(loadReviewConfig());
  let error = $state(false);
  let copied = $state<"" | "ok" | "failed">("");

  const SAMPLE = { url: "https://github.com/acme/api/pull/42", repo: "acme/api", number: 42, title: "Add retry to webhooks" };
  const preview = $derived(renderPrompt(config, SAMPLE));

  function store(next: ReviewConfig) {
    config = next;
    error = !saveReviewConfig(next);
  }
  const setMode = (mode: ReviewMode) => store({ ...config, mode });
  const setTemplate = (template: string) => store({ ...config, template });
  // The text field is the source while typing; the stored map is what parses from it.
  let repoText = $state(formatRepoPrompts(loadReviewConfig().repos));
  function setRepos(text: string) {
    repoText = text;
    const { repos: _old, ...rest } = config;
    const repos = parseRepoPrompts(text);
    store(repos ? { ...rest, repos } : rest);
  }

  async function copyAgent() {
    try {
      await navigator.clipboard.writeText(EXAMPLE_AGENT);
      copied = "ok";
    } catch {
      copied = "failed";
    }
  }
</script>

<div class="claude-settings" data-testid="settings-claude">
  <div class="srow">
    <div class="lab">
      <span class="name" id="cr-mode">Review prompt</span>
      <p class="help">What a new Claude session starts with when you choose "Open in Claude" on a pull request. It is only prefilled: you read it and press Enter.</p>
    </div>
    <fieldset class="seg" aria-labelledby="cr-mode" data-testid="claude-mode">
      <label class="opt"><input type="radio" name="cr-mode" value="builtin" checked={config.mode === "builtin"} onchange={() => setMode("builtin")} /><span>Built-in review</span></label>
      <label class="opt"><input type="radio" name="cr-mode" value="custom" checked={config.mode === "custom"} onchange={() => setMode("custom")} /><span>Custom prompt</span></label>
    </fieldset>
  </div>

  {#if config.mode === "custom"}
    <div class="srow stack">
      <div class="lab">
        <label class="name" for="cr-template">Your prompt</label>
        <p class="help">
          Placeholders are filled in for each PR:
          {#each PLACEHOLDERS as [token, what], i (token)}<code title={what}>{token}</code>{i < PLACEHOLDERS.length - 1 ? " " : ""}{/each}.
          Name your own agent in it to review with that agent.
        </p>
      </div>
      <textarea id="cr-template" class="tpl" rows="3" value={config.template} oninput={(e) => setTemplate((e.currentTarget as HTMLTextAreaElement).value)} data-testid="claude-template"></textarea>
    </div>
  {/if}

  <div class="srow stack">
    <div class="lab">
      <label class="name" for="cr-repos">Prompt for one repo</label>
      <p class="help">One per line, as <code>owner/name: prompt</code>. A repo listed here uses its own prompt, whichever choice is made above.</p>
    </div>
    <textarea id="cr-repos" class="tpl" rows="3" value={repoText} oninput={(e) => setRepos((e.currentTarget as HTMLTextAreaElement).value)} data-testid="claude-repos"></textarea>
  </div>

  <div class="srow stack">
    <div class="lab"><span class="name">Preview</span><p class="help">For a sample pull request.</p></div>
    <pre class="preview" data-testid="claude-preview">{preview}</pre>
  </div>

  <div class="srow stack">
    <div class="lab">
      <span class="name">Set up your own review agent</span>
      <p class="help">An agent is a Markdown file that tells Claude Code how to review. Save one, then point the custom prompt at it.</p>
    </div>
    <ol class="steps">
      <li>Save the example below as <code>~/.claude/agents/pr-reviewer.md</code> (for every project), or as <code>.claude/agents/pr-reviewer.md</code> inside one repo. Edit its instructions to match how you review.</li>
      <li>Choose <b>Custom prompt</b> and use a prompt that names the agent.</li>
      <li>Choose <b>Open in Claude</b> on a pull request. The new session opens in the repo's checkout when there is one.</li>
    </ol>
    <div class="acts">
      <button type="button" class="btn" data-testid="claude-use-example" onclick={() => store({ mode: "custom", template: EXAMPLE_TEMPLATE })}>Use the example prompt</button>
      <button type="button" class="btn" data-testid="claude-copy-agent" onclick={copyAgent}>Copy example agent file</button>
      {#if copied === "ok"}<span class="msg" role="status">Copied.</span>{:else if copied === "failed"}<span class="msg error" role="alert">Could not copy. Select the text below instead.</span>{/if}
    </div>
    <details class="eg">
      <summary>Show the example agent file</summary>
      <pre>{EXAMPLE_AGENT}</pre>
    </details>
  </div>

  {#if error}
    <div class="srow"><p class="msg error" role="alert">This setting could not be stored.</p></div>
  {/if}
</div>

<style>
  .claude-settings { font: var(--t-body); color: var(--text); }
  .seg { display: inline-flex; margin: 0; padding: 2px; gap: 2px; border: 0; border-radius: var(--r-md); background: var(--neutral-bg); }
  .seg .opt { position: relative; display: block; }
  .seg input { position: absolute; inset: 0; opacity: 0; margin: 0; cursor: pointer; }
  .seg span { display: block; padding: 5px 12px; border-radius: var(--r-sm); color: var(--text-2); font-weight: 500; white-space: nowrap; }
  .seg .opt:has(input:checked) span { background: var(--surface); color: var(--text); box-shadow: 0 0 0 1px var(--border-2); }
  .seg .opt:has(input:focus-visible) span { outline: 2px solid var(--needs); }
  .tpl { width: 100%; box-sizing: border-box; padding: var(--s-2) var(--s-3); border: 1px solid var(--border-2); border-radius: var(--r-md); background: var(--surface); color: var(--text); font: var(--t-mono); resize: vertical; }
  .tpl:focus-visible { outline: 2px solid var(--needs); outline-offset: 1px; }
  .preview, .eg pre { margin: 0; padding: var(--s-2) var(--s-3); border: 1px solid var(--border); border-radius: var(--r-md); background: var(--bg); font: var(--t-mono); white-space: pre-wrap; overflow-wrap: anywhere; max-width: 100%; box-sizing: border-box; }
  .eg pre { max-height: 280px; overflow: auto; }
  code { padding: 0 var(--s-1); border-radius: var(--r-xs); background: var(--neutral-bg); color: var(--neutral-fg); font: var(--t-mono); }
  .steps { margin: 0; padding-left: var(--s-5); color: var(--text-2); display: flex; flex-direction: column; gap: var(--s-1); }
  .acts { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s-2); }
  .eg summary { cursor: pointer; color: var(--needs-fg); font: var(--t-chip); margin-bottom: var(--s-2); }
  .msg.error { color: var(--fail-fg); margin: 0; }
</style>
