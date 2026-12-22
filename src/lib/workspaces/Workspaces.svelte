<script lang="ts">
  import EmptyState from "../ui/EmptyState.svelte";
  // U31: named workspaces. Create, rename and delete them here; selecting one
  // scopes the inbox through onselect. The parent stores the list (onchange).
  let {
    workspaces = [],
    selected = null,
    onchange = () => {},
    onselect = () => {},
    oncreate,
    onrename,
    ondelete,
  }: {
    workspaces?: string[];
    selected?: string | null;
    onchange?: (names: string[]) => void;
    onselect?: (name: string | null) => void;
    /** Stores the change first; resolves to a plain-text error, or null when it was saved. */
    oncreate?: (name: string) => Promise<string | null>;
    onrename?: (from: string, to: string) => Promise<string | null>;
    ondelete?: (name: string) => Promise<string | null>;
  } = $props();

  const MAX_NAME = 50;

  // The editable copy starts from the stored names.
  // svelte-ignore state_referenced_locally
  let list = $state<string[]>([...workspaces]);
  let draft = $state("");
  let editing = $state<string | null>(null);
  let renameTo = $state("");
  let error = $state<string | null>(null);

  function clean(name: string): string {
    return name.trim().slice(0, MAX_NAME);
  }

  function taken(name: string, except: string | null = null): boolean {
    const key = name.toLowerCase();
    return list.some((n) => n.toLowerCase() === key && n !== except);
  }

  function commit(next: string[]) {
    list = next;
    onchange([...next]);
  }

  let confirming = $state<string | null>(null);
  let busy = $state(false);

  /** Runs the storing hook (when given); true when the change may be shown. */
  async function stored(save: (() => Promise<string | null>) | null): Promise<boolean> {
    if (!save) return true;
    busy = true;
    try {
      const err = await save();
      if (err) error = err;
      return err === null;
    } finally {
      busy = false;
    }
  }

  async function create() {
    if (busy) return;
    const name = clean(draft);
    if (name === "") return (error = "Name the workspace.");
    if (taken(name)) return (error = `"${name}" already exists.`);
    if (!(await stored(oncreate ? () => oncreate(name) : null))) return;
    commit([...list, name]);
    draft = "";
    error = null;
  }

  function startRename(name: string) {
    editing = name;
    renameTo = name;
    error = null;
  }

  async function rename(from: string) {
    if (busy) return;
    const name = clean(renameTo);
    if (name === "") return (error = "Name the workspace.");
    if (taken(name, from)) return (error = `"${name}" already exists.`);
    if (!(await stored(onrename ? () => onrename(from, name) : null))) return;
    commit(list.map((n) => (n === from ? name : n)));
    if (selected === from) onselect(name);
    editing = null;
    error = null;
  }

  async function remove(name: string) {
    if (busy) return;
    error = null;
    if (!(await stored(ondelete ? () => ondelete(name) : null))) return;
    confirming = null;
    commit(list.filter((n) => n !== name));
    if (selected === name) onselect(null);
  }
</script>

<section class="workspaces" aria-labelledby="workspaces-title">
  <h2 id="workspaces-title">Workspaces</h2>

  <form onsubmit={(e) => { e.preventDefault(); create(); }}>
    <label for="workspace-name">New workspace</label>
    <input id="workspace-name" bind:value={draft} maxlength={MAX_NAME} />
    <button type="submit">Create</button>
  </form>

  {#if error}
    <p role="alert">{error}</p>
  {/if}

  {#if list.length === 0}
    <EmptyState icon="users" title="No workspaces yet" testid="workspaces-empty" body="A workspace is a named view of your repos, such as one team or one client. Selecting it in the sidebar narrows the inbox to its repos. Give it a name above to make the first one." />
  {/if}
  <ul>
    {#each list as name (name)}
      <li>
        {#if editing === name}
          <label for="rename-{name}">Rename {name}</label>
          <input id="rename-{name}" bind:value={renameTo} maxlength={MAX_NAME} />
          <button type="button" onclick={() => rename(name)}>Save name</button>
          <button type="button" onclick={() => (editing = null)}>Cancel</button>
        {:else}
          <button type="button" aria-pressed={selected === name} onclick={() => onselect(selected === name ? null : name)}>
            {name}
          </button>
          <button type="button" onclick={() => startRename(name)}>Rename</button>
          {#if confirming === name}
            <span role="group" aria-label="Confirm delete {name}">Delete {name}?</span>
            <button type="button" onclick={() => remove(name)}>Confirm delete</button>
            <button type="button" onclick={() => (confirming = null)}>Keep</button>
          {:else}
            <button type="button" onclick={() => (confirming = name)}>Delete</button>
          {/if}
        {/if}
      </li>
    {/each}
  </ul>
</section>

<style>
  .workspaces { padding: var(--s-5) var(--s-7) var(--s-3); font: var(--t-body); color: var(--text); max-width: 720px; }
  h2 { margin: 0 0 var(--s-4); font: var(--t-count); font-size: 44px; line-height: 1.1; letter-spacing: -0.02em; }
  form { display: flex; align-items: center; gap: var(--s-2); margin-bottom: var(--s-4); }
  form label { color: var(--text-2); font-weight: 500; }
  input { height: 32px; padding: 0 var(--s-2); border: 1px solid var(--border-2); border-radius: var(--r-md); background: var(--surface); color: var(--text); font: var(--t-body); }
  form input { flex: 1; max-width: 280px; }
  ul { margin: 0; padding: 0; list-style: none; border-bottom: 1px solid var(--border); }
  ul:empty { display: none; }
  li { display: flex; align-items: center; gap: var(--s-2); padding: var(--s-3) var(--s-1); border-top: 1px solid var(--border); }
  li > button:first-child { flex: 1; min-width: 0; height: auto; min-height: 30px; padding: var(--s-1) 0; overflow-wrap: anywhere; text-align: left; border: 0; background: none; font-weight: 600; color: var(--text); }
  li > button:first-child[aria-pressed="true"] { color: var(--needs-fg); }
  button { height: 30px; padding: 0 var(--s-3); border: 1px solid var(--border-2); border-radius: var(--r-md); background: var(--surface); color: var(--text); font: var(--t-body); cursor: pointer; }
  form button { border-color: var(--primary); background: var(--primary); color: var(--on-primary); }
  li > :not(:first-child) { flex: none; white-space: nowrap; }
  li > input { flex: 1 1 auto; min-width: 0; }
  [role="alert"] { color: var(--fail-fg); }
  [role="group"] { color: var(--attn-fg); font-weight: 500; }
</style>
