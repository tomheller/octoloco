<script module lang="ts">
  // U32: which repos a workspace mutes, and which orgs it includes. A muted
  // repo is left out of the inbox rows the workspace shows.
  export type MuteRepo = { full_name: string; org: string };

  /** The rows the inbox keeps: everything except repos muted (case-insensitive). */
  export function inboxWithoutMuted<T>(
    rows: T[],
    muted: readonly string[],
    repoOf: (row: T) => string = (r) => (r as { full_name: string }).full_name,
  ): T[] {
    if (muted.length === 0) return rows;
    const off = new Set(muted.map((m) => m.toLowerCase()));
    return rows.filter((r) => !off.has(repoOf(r).toLowerCase()));
  }
</script>

<script lang="ts">
  let {
    repos = [],
    muted = [],
    orgs = [],
    included = [],
    onmute = () => {},
    ontoggle = () => {},
  }: {
    repos?: MuteRepo[];
    muted?: string[];
    orgs?: string[];
    included?: string[];
    onmute?: (fullName: string, muted: boolean) => void;
    ontoggle?: (org: string, on: boolean) => void;
  } = $props();

  function isMuted(name: string): boolean {
    const key = name.toLowerCase();
    return muted.some((m) => m.toLowerCase() === key);
  }
</script>

<section class="workspace-mute" aria-labelledby="workspace-mute-title">
  <h3 id="workspace-mute-title">Repos and orgs</h3>

  <fieldset>
    <legend>Orgs</legend>
    {#each orgs as org (org)}
      <label>
        <input
          type="checkbox"
          checked={included.includes(org)}
          onchange={(e) => ontoggle(org, (e.currentTarget as HTMLInputElement).checked)}
        />
        {org}
      </label>
    {/each}
  </fieldset>

  <fieldset>
    <legend>Repos</legend>
    {#each repos as repo (repo.full_name)}
      <label>
        <input
          type="checkbox"
          checked={isMuted(repo.full_name)}
          onchange={(e) => onmute(repo.full_name, (e.currentTarget as HTMLInputElement).checked)}
        />
        Mute {repo.full_name}
      </label>
    {/each}
  </fieldset>
</section>
