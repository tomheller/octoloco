<script lang="ts">
  import type { ChecklistEntry } from "../../bindings";
  import DetailSection from "./DetailSection.svelte";

  let {
    prId,
    note = null,
    checklist = [],
    loading = false,
    noteSaving = false,
    checklistSaving = false,
    error = null,
    saveNote = async () => {},
    saveChecklist = async () => {},
  }: {
    prId: string;
    note?: string | null;
    checklist?: readonly ChecklistEntry[];
    loading?: boolean;
    noteSaving?: boolean;
    checklistSaving?: boolean;
    error?: string | null;
    saveNote?: (body: string) => Promise<void>;
    saveChecklist?: (items: ChecklistEntry[]) => Promise<void>;
  } = $props();

  // The drafts start from the saved values; a later PR re-seeds them below.
  // svelte-ignore state_referenced_locally
  let draftNote = $state(note ?? "");
  // svelte-ignore state_referenced_locally
  let draftChecklist = $state<ChecklistEntry[]>(checklist.map((item) => ({ ...item })));
  let draftOwner = $state<string | null>(null);
  let hydrated = $state(false);
  let newLabel = $state("");

  $effect(() => {
    if (draftOwner !== prId) {
      draftOwner = prId;
      hydrated = false;
      draftNote = "";
      draftChecklist = [];
    }
    if (!loading && !hydrated) {
      draftNote = note ?? "";
      draftChecklist = checklist.map((item) => ({ ...item }));
      hydrated = true;
    }
  });

  const savedNote = $derived(note ?? "");
  const noteChanged = $derived(draftNote !== savedNote);
  const checklistChanged = $derived(JSON.stringify(draftChecklist) !== JSON.stringify(checklist));

  function updateLabel(index: number, label: string) {
    draftChecklist = draftChecklist.map((item, i) => (i === index ? { ...item, label } : item));
  }

  function updateChecked(index: number, checked: boolean) {
    draftChecklist = draftChecklist.map((item, i) => (i === index ? { ...item, checked } : item));
  }

  function addItem() {
    const label = newLabel.trim();
    if (!label) return;
    draftChecklist = [...draftChecklist, { label, checked: false }];
    newLabel = "";
  }

  function removeItem(index: number) {
    draftChecklist = draftChecklist.filter((_, i) => i !== index);
  }
</script>

<DetailSection id="private-review" title="Private notes & checklist">
  {#if loading}
    <p class="muted" role="status" data-testid="local-review-loading">Loading private review notes…</p>
  {:else}
    {#if error}
      <p class="error" role="alert" data-testid="local-review-error">{error}</p>
    {/if}

    <div class="grid">
    <div class="block">
      <label for="private-pr-note">Private note</label>
      <textarea
        id="private-pr-note"
        aria-label="Private PR note"
        rows="4"
        placeholder="Only stored on this device"
        bind:value={draftNote}
        disabled={noteSaving}
        data-testid="private-pr-note"
      ></textarea>
      {#if noteChanged}<span class="dirty" data-testid="note-unsaved">Unsaved changes</span>{/if}
      <button
        type="button"
        class="btn sm save"
        disabled={noteSaving || !noteChanged}
        onclick={() => void saveNote(draftNote)}
        data-testid="save-private-note"
      >{noteSaving ? "Saving…" : "Save note"}</button>
    </div>

    <div class="block checklist-block">
      <h4>Checklist</h4>
      {#if draftChecklist.length}
        <ul data-testid="private-checklist">
          {#each draftChecklist as item, index (`${index}:${item.label}`)}
            <li data-testid="private-checklist-item">
              <input
                type="checkbox"
                aria-label={`Complete ${item.label || `checklist item ${index + 1}`}`}
                checked={item.checked}
                disabled={checklistSaving}
                onchange={(event) => updateChecked(index, event.currentTarget.checked)}
              />
              <input
                type="text"
                aria-label={`Checklist item ${index + 1}`}
                value={item.label}
                disabled={checklistSaving}
                oninput={(event) => updateLabel(index, event.currentTarget.value)}
              />
              <button
                type="button"
                class="btn sm remove"
                aria-label={`Remove ${item.label || `checklist item ${index + 1}`}`}
                disabled={checklistSaving}
                onclick={() => removeItem(index)}
              >Remove</button>
            </li>
          {/each}
        </ul>
      {:else}
        <p class="muted" data-testid="private-checklist-empty">No checklist items.</p>
      {/if}
      <form class="add" onsubmit={(event) => { event.preventDefault(); addItem(); }}>
        <label for="new-private-checklist-item">Add checklist item</label>
        <div class="add-row">
          <input
            id="new-private-checklist-item"
            type="text"
            bind:value={newLabel}
            disabled={checklistSaving}
            data-testid="new-private-checklist-item"
          />
          <button type="submit" class="btn sm" disabled={checklistSaving || !newLabel.trim()}>Add</button>
        </div>
      </form>
      {#if checklistChanged}<span class="dirty" data-testid="checklist-unsaved">Unsaved changes</span>{/if}
      <button
        type="button"
        class="btn sm save"
        disabled={checklistSaving || !checklistChanged}
        onclick={() => void saveChecklist(draftChecklist.map((item) => ({ ...item })))}
        data-testid="save-private-checklist"
      >{checklistSaving ? "Saving…" : "Save checklist"}</button>
    </div>
    </div>
  {/if}
</DetailSection>

<style>
  .grid { display: grid; grid-template-columns: minmax(0, 1fr); gap: var(--s-5); }
  @container (min-width: 640px) {
    .grid { grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); }
  }
  label, h4 { display: block; margin: 0 0 var(--s-2); font: var(--t-label); text-transform: uppercase; letter-spacing: 0.06em; color: var(--muted); }
  h4 { font-size: 11px; }
  textarea, input[type="text"] {
    box-sizing: border-box;
    width: 100%;
    border: 1px solid var(--border-2);
    border-radius: var(--r-md);
    padding: var(--s-2) var(--s-3);
    background: var(--bg);
    color: var(--text);
    font: var(--t-body);
  }
  textarea:focus, input[type="text"]:focus { border-color: var(--needs); outline: 0; box-shadow: 0 0 0 3px var(--needs-bg); }
  textarea { resize: vertical; line-height: 1.5; }
  ul { display: grid; gap: var(--s-2); margin: 0 0 var(--s-3); padding: 0; list-style: none; }
  li, .add-row { display: flex; align-items: center; gap: var(--s-2); }
  li input[type="text"] { min-width: 0; }
  .save { margin-top: var(--s-3); }
  .dirty { margin: var(--s-3) var(--s-3) 0 0; color: var(--attn-fg); font: var(--t-chip); }
  .remove { flex: 0 0 auto; }
  .add { margin-top: var(--s-3); }
  .add-row input { flex: 1; }
  .muted, .error { margin: 0 0 var(--s-2); font: var(--t-body); color: var(--muted); }
  .error { color: var(--fail-fg); }
</style>
