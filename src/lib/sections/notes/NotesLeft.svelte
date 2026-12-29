<script lang="ts">
  /**
   * Left panel of the Notes section: search, the list and the "New note" action.
   *
   * Notes come from the core module (`notes_sync.rs`); the list shows the merged
   * state, tombstones excluded. Refreshing happens on entering the section and on
   * `notes-changed`, not by a button.
   */
  import { i18n } from '$lib/i18n';
  import { ScrollArea } from '$lib/components/ui/scroll-area/index.js';
  import { NEW_NOTE, notesState } from '$lib/stores/notesStore.svelte';

  const visible = $derived(
    notesState.notes
      .filter((n) => !n.deleted)
      .filter((n) => {
        const q = notesState.query.trim().toLowerCase();
        if (!q) return true;
        return (
          n.title.toLowerCase().includes(q) ||
          n.body.toLowerCase().includes(q) ||
          n.tags.some((t) => t.toLowerCase().includes(q))
        );
      })
  );

  function preview(note: { body: string; title: string }): string {
    const text = note.body.trim() || note.title.trim() || i18n.t('Untitled');
    return text.length > 80 ? `${text.slice(0, 80)}…` : text;
  }

  function date(ms: number): string {
    if (!ms) return '';
    try {
      return new Date(ms).toLocaleDateString();
    } catch {
      return '';
    }
  }
</script>

<div class="flex flex-col h-full border-r border-border bg-card">
  <div class="p-4 border-b border-border flex justify-between items-center">
    <span class="font-bold text-lg text-primary">{i18n.t('Notes')}</span>
    <button
      type="button"
      onclick={() => (notesState.selectedId = NEW_NOTE)}
      class="text-xs px-2 py-1 bg-primary text-primary-foreground rounded hover:opacity-90"
    >
      {i18n.t('New note')}
    </button>
  </div>

  <div class="p-2 border-b border-border">
    <input
      bind:value={notesState.query}
      placeholder={i18n.t('Search notes')}
      class="w-full h-9 border border-input rounded-md px-3 text-sm bg-background"
    />
  </div>

  <ScrollArea class="flex-1 min-h-0">
    {#if notesState.loading && !notesState.loaded}
      <p class="p-4 text-muted-foreground text-sm">{i18n.t('Loading notes...')}</p>
    {:else if visible.length === 0}
      <p class="p-4 text-muted-foreground text-sm italic">{i18n.t('No notes yet')}</p>
    {:else}
      <div class="p-2 space-y-1">
        {#each visible as note (note.id)}
          <button
            type="button"
            onclick={() => (notesState.selectedId = note.id)}
            class="w-full text-left p-3 rounded-md hover:bg-secondary transition-colors {notesState.selectedId === note.id
              ? 'bg-secondary'
              : ''}"
          >
            <div class="flex items-center justify-between gap-2">
              <span class="font-medium truncate">{note.title || i18n.t('Untitled')}</span>
              <span class="text-xs text-muted-foreground shrink-0">{date(note.updated_at)}</span>
            </div>
            <div class="text-xs text-muted-foreground truncate mt-1">{preview(note)}</div>
          </button>
        {/each}
      </div>
    {/if}
  </ScrollArea>
</div>
