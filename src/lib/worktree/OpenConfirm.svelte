<script lang="ts">
  // W8: the confirmation shown before a PR worktree is opened. It states the
  // path, the origin fetch and where to launch from the open_worktree plan.
  // The editor is preselected; the terminal or a Claude Code session in the
  // worktree can be chosen instead.
  import Icon from "../shell/Icon.svelte";
  import type { LaunchChoice } from "./openFlow";

  type OpenPlanView = {
    path: string;
    fetch: { remote: string; refspec: string };
    launch: LaunchChoice;
  };

  let {
    plan,
    onconfirm = () => {},
    oncancel = () => {},
  }: {
    plan: OpenPlanView;
    onconfirm?: (plan: OpenPlanView) => void;
    oncancel?: () => void;
  } = $props();

  let launch = $state<LaunchChoice>("editor");

  const CHOICES: ReadonlyArray<{ id: LaunchChoice; label: string; hint: string; icon: string }> = [
    { id: "editor", label: "Editor", hint: "Open the folder in your editor", icon: "code" },
    { id: "terminal", label: "Terminal", hint: "Start a shell in the folder", icon: "terminal" },
    { id: "claude", label: "Claude", hint: "Review in Claude Code desktop", icon: "bot" },
  ];
</script>

<section class="open-confirm" aria-labelledby="open-confirm-title">
  <header>
    <span class="badge" aria-hidden="true"><Icon name="worktree" size={18} /></span>
    <div>
      <h2 id="open-confirm-title">Open worktree</h2>
      <p class="sub">Checks out this pull request in its own folder.</p>
    </div>
  </header>

  <dl>
    <div class="fact">
      <dt>Path</dt>
      <dd data-testid="open-path"><code title={plan.path}>{plan.path}</code></dd>
    </div>
    <div class="fact">
      <dt>Fetch</dt>
      <dd data-testid="open-fetch">From <code>{plan.fetch.remote}</code>: <code>{plan.fetch.refspec}</code></dd>
    </div>
  </dl>

  <fieldset>
    <legend>Then launch</legend>
    <div class="choices">
      {#each CHOICES as c (c.id)}
        <label class="choice" class:on={launch === c.id}>
          <input type="radio" name="launch" value={c.id} aria-label={c.label} bind:group={launch} />
          <span class="ico" aria-hidden="true"><Icon name={c.icon} size={18} /></span>
          <span class="t">{c.label}</span>
          <span class="h">{c.hint}</span>
        </label>
      {/each}
    </div>
  </fieldset>

  <div class="actions">
    <button type="button" class="btn" onclick={oncancel}>Cancel</button>
    <button type="button" class="btn primary" onclick={() => onconfirm({ ...plan, launch })}>Open</button>
  </div>
</section>

<style>
  .open-confirm { display: flex; flex-direction: column; gap: var(--s-4); padding: var(--s-5); }
  header { display: flex; align-items: center; gap: var(--s-3); }
  .badge { display: grid; place-items: center; width: 36px; height: 36px; flex: none; border-radius: var(--r-lg); background: var(--needs-bg); color: var(--needs-fg); }
  h2 { margin: 0; font: var(--t-heading); font-weight: 600; color: var(--text); }
  .sub { margin: 2px 0 0; font: var(--t-body); color: var(--muted); }
  dl { display: flex; flex-direction: column; margin: 0; border: 1px solid var(--border); border-radius: var(--r-lg); background: var(--bg); }
  .fact { display: grid; grid-template-columns: 56px minmax(0, 1fr); gap: var(--s-3); padding: var(--s-3) var(--s-4); align-items: baseline; }
  .fact + .fact { border-top: 1px solid var(--border); }
  dt { font: var(--t-chip); font-weight: 600; text-transform: uppercase; letter-spacing: .04em; color: var(--muted); }
  dd { margin: 0; min-width: 0; font: var(--t-body); color: var(--text-2); overflow-wrap: anywhere; }
  code { font: var(--t-mono); color: var(--text); }
  fieldset { margin: 0; padding: 0; border: 0; min-width: 0; }
  legend { padding: 0; margin-bottom: var(--s-2); font: var(--t-chip); font-weight: 600; text-transform: uppercase; letter-spacing: .04em; color: var(--muted); }
  .choices { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: var(--s-2); }
  .choice {
    position: relative;
    display: grid;
    grid-template-columns: auto 1fr;
    grid-template-areas: "ico t" "h h";
    align-items: center;
    gap: var(--s-1) var(--s-2);
    padding: var(--s-3);
    border: 1px solid var(--border-2);
    border-radius: var(--r-lg);
    background: var(--surface);
    color: var(--text-2);
    cursor: pointer;
  }
  .choice:hover { background: var(--hover); }
  .choice.on { border-color: var(--needs); background: var(--needs-bg); color: var(--needs-fg); }
  .choice input { position: absolute; inset: 0; opacity: 0; margin: 0; cursor: pointer; }
  .choice:has(input:focus-visible) { outline: 2px solid var(--needs); outline-offset: 1px; }
  .ico { grid-area: ico; display: inline-flex; }
  .t { grid-area: t; font: var(--t-body); font-weight: 600; color: var(--text); }
  .h { grid-area: h; font: var(--t-chip); color: var(--muted); }
  .choice.on .t { color: var(--needs-fg); }
  .actions { display: flex; justify-content: flex-end; gap: var(--s-2); }
  @media (max-width: 520px) { .choices { grid-template-columns: 1fr; } }
</style>
