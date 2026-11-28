<script lang="ts">
  // U31: named workspaces. Create, rename and delete them here; selecting one
  // scopes the inbox through onselect. The parent stores the list (onchange).
  let {
    workspaces = [],
    selected = null,
    onchange = () => {},
    onselect = () => {},
  }: {
    workspaces?: string[];
    selected?: string | null;
    onchange?: (names: string[]) => void;
    onselect?: (name: string | null) => void;
  } = $props();

  const MAX_NAME = 50;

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

  function create() {
    const name = clean(draft);
    if (name === "") return (error = "Name the workspace.");
    if (taken(name)) return (error = `"${name}" already exists.`);
    commit([...list, name]);
    draft = "";
    error = null;
  }

  function startRename(name: string) {
    editing = name;
    renameTo = name;
    error = null;
  }

  function rename(from: string) {
    const name = clean(renameTo);
    if (name === "") return (error = "Name the workspace.");
    if (taken(name, from)) return (error = `"${name}" already exists.`);
    commit(list.map((n) => (n === from ? name : n)));
    if (selected === from) onselect(name);
    editing = null;
    error = null;
  }

  function remove(name: string) {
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
          <button type="button" onclick={() => remove(name)}>Delete</button>
        {/if}
      </li>
    {/each}
  </ul>
</section>
