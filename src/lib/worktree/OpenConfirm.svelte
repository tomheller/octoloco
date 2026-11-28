<script lang="ts">
  // W8: the confirmation shown before a PR worktree is opened. It states the
  // path, the origin fetch and the launch action from the open_worktree plan.
  // The editor is preselected; the user can choose the terminal instead.
  type LaunchChoice = "editor" | "terminal";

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
</script>

<section class="open-confirm" aria-labelledby="open-confirm-title">
  <h2 id="open-confirm-title">Open worktree</h2>

  <dl>
    <dt>Path</dt>
    <dd data-testid="open-path"><code>{plan.path}</code></dd>

    <dt>Fetch</dt>
    <dd data-testid="open-fetch">
      From <code>{plan.fetch.remote}</code>: <code>{plan.fetch.refspec}</code>
    </dd>
  </dl>

  <fieldset>
    <legend>Then launch</legend>
    <label>
      <input type="radio" name="launch" value="editor" bind:group={launch} />
      Editor
    </label>
    <label>
      <input type="radio" name="launch" value="terminal" bind:group={launch} />
      Terminal
    </label>
  </fieldset>

  <div class="actions">
    <button type="button" onclick={oncancel}>Cancel</button>
    <button type="button" onclick={() => onconfirm({ ...plan, launch })}>Open</button>
  </div>
</section>
