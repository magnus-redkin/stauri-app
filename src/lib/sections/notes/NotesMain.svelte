<script lang="ts">
  /**
   * Right panel of the Notes section: the editor of the selected note.
   *
   * A new note is created on first save (`notes_put` with an empty id); editing an
   * existing one appends an update record. Deletion appends a tombstone. The core
   * module queues each record and sends it in the background.
   */
  import { untrack } from 'svelte';
  import { i18n } from '$lib/i18n';
  import {
    NEW_NOTE,
    deleteNote,
    notesState,
    saveNote,
  } from '$lib/stores/notesStore.svelte';

  const COLORS = ['', 'red', 'orange', 'yellow', 'green', 'blue', 'purple'];
  const COLOR_CLASSES: Record<string, string> = {
    '': 'bg-muted border-border',
    red: 'bg-red-500 border-red-500',
    orange: 'bg-orange-500 border-orange-500',
    yellow: 'bg-yellow-400 border-yellow-400',
    green: 'bg-green-500 border-green-500',
    blue: 'bg-blue-500 border-blue-500',
    purple: 'bg-purple-500 border-purple-500',
  };

  let title = $state('');
  let body = $state('');
  let tagsText = $state('');
  let color = $state('');
  let dirty = $state(false);
  let saving = $state(false);

  const isOpen = $derived(notesState.selectedId !== '');
  const isNew = $derived(notesState.selectedId === NEW_NOTE);
  const selected = $derived(
    isOpen && !isNew
      ? (notesState.notes.find((n) => n.id === notesState.selectedId && !n.deleted) ?? null)
      : null
  );

  // Load the draft when another note (or a new one) is opened. Reading the note
  // inside `untrack` keeps a background reload from wiping what is being typed.
  let loadedId = '';
  $effect(() => {
    const id = notesState.selectedId;
    if (id === loadedId) return;
    loadedId = id;
    const note =
      id === '' || id === NEW_NOTE
        ? null
        : untrack(() => notesState.notes.find((n) => n.id === id && !n.deleted) ?? null);
    title = note?.title ?? '';
    body = note?.body ?? '';
    tagsText = note ? note.tags.join(', ') : '';
    color = note?.color ?? '';
    dirty = false;
  });

  async function save(): Promise<void> {
    if (saving || !isOpen) return;
    saving = true;
    try {
      const savedId = await saveNote({
        id: isNew ? '' : notesState.selectedId,
        title,
        body,
        tags: tagsText
          .split(',')
          .map((t) => t.trim())
          .filter(Boolean),
        color,
      });
      if (savedId) {
        dirty = false;
        if (isNew) {
          // The draft stays as typed; do not reload it from the stored copy.
          loadedId = savedId;
          notesState.selectedId = savedId;
        }
      }
    } finally {
      saving = false;
    }
  }

  async function remove(): Promise<void> {
    if (!selected) return;
    if (!window.confirm(i18n.t('Delete this note?'))) return;
    if (await deleteNote(selected.id)) notesState.selectedId = '';
  }
</script>

<div class="flex flex-col h-full bg-card">
  {#if !isOpen}
    <div class="flex-1 flex flex-col items-center justify-center gap-3 p-6 text-muted-foreground">
      <p class="text-sm">{i18n.t('Select a note or create a new one')}</p>
      <button
        type="button"
        onclick={() => (notesState.selectedId = NEW_NOTE)}
        class="text-sm px-3 py-1.5 bg-primary text-primary-foreground rounded hover:opacity-90"
      >
        {i18n.t('New note')}
      </button>
    </div>
  {:else}
    <div class="shrink-0 flex items-center gap-2 p-3 border-b border-border">
      <input
        bind:value={title}
        oninput={() => (dirty = true)}
        placeholder={i18n.t('Title')}
        aria-label={i18n.t('Title')}
        class="flex-1 h-9 border border-input rounded-md px-3 text-base font-medium bg-background"
      />
      <button
        type="button"
        onclick={save}
        disabled={saving || (!dirty && !isNew)}
        class="text-sm px-3 py-1.5 bg-primary text-primary-foreground rounded hover:opacity-90 disabled:opacity-40"
      >
        {saving ? i18n.t('Saving…') : i18n.t('Save')}
      </button>
      {#if selected}
        <button
          type="button"
          onclick={remove}
          class="text-sm px-3 py-1.5 border border-destructive text-destructive rounded hover:bg-destructive/10"
        >
          {i18n.t('Delete')}
        </button>
      {/if}
    </div>

    {#if notesState.error}
      <p class="px-3 py-2 text-xs text-destructive border-b border-border">{notesState.error}</p>
    {/if}
    {#if notesState.refreshing}
      <p class="px-3 py-2 text-xs text-muted-foreground border-b border-border">
        {i18n.t('Updating…')}
      </p>
    {/if}

    <textarea
      bind:value={body}
      oninput={() => (dirty = true)}
      placeholder={i18n.t('Write a note…')}
      aria-label={i18n.t('Body')}
      class="flex-1 min-h-0 resize-none w-full p-4 bg-background text-sm text-foreground outline-none"
    ></textarea>

    <div class="shrink-0 flex flex-wrap items-center gap-3 p-3 border-t border-border">
      <input
        bind:value={tagsText}
        oninput={() => (dirty = true)}
        placeholder={i18n.t('Tags, comma separated')}
        aria-label={i18n.t('Tags, comma separated')}
        class="flex-1 min-w-40 h-9 border border-input rounded-md px-3 text-sm bg-background"
      />
      <div class="flex items-center gap-1.5">
        {#each COLORS as option (option)}
          <button
            type="button"
            onclick={() => {
              color = option;
              dirty = true;
            }}
            class="w-6 h-6 rounded-full border {COLOR_CLASSES[option]} {color === option
              ? 'ring-2 ring-primary ring-offset-1'
              : ''}"
            aria-label={option || i18n.t('No color')}
            title={option || i18n.t('No color')}
          ></button>
        {/each}
      </div>
    </div>
  {/if}
</div>
