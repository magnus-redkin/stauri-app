<script lang="ts">
  /**
   * Left panel of the Notes section: search, the list, the "New note" action and
   * "Send" for a note.
   *
   * Notes come from the core module (`notes_sync.rs`); the list shows the merged
   * state, tombstones excluded. Refreshing happens on entering the section and on
   * `notes-changed`, not by a button.
   *
   * A note can be sent to any correspondent of the current contact list — Status
   * and Logos contacts together, from `roster`. It arrives as a chat message with
   * the note's title and text. The menu opens from the right mouse button and
   * from the "⋮" button, so touch screens have the same action.
   */
  import { i18n } from '$lib/i18n';
  import { ScrollArea } from '$lib/components/ui/scroll-area/index.js';
  import { NEW_NOTE, notesState } from '$lib/stores/notesStore.svelte';
  import ContextMenu from '$lib/components/ContextMenu.svelte';
  import { buildMenu } from '$lib/utils/contextMenu';
  import type { MenuItem } from '$lib/components/ContextMenu.svelte';
  import PickDialog, { type PickItem } from '$lib/components/PickDialog.svelte';
  import { loadRoster, rosterEntries } from '$lib/stores/roster.svelte';
  import { sendMessage } from '$lib/chat/api';
  import { formatError } from '$lib/utils/errors';
  import { warn } from '$lib/utils/log';
  import type { NoteItem } from '$lib/notes/api';

  /**
   * Open context menu: screen point and the note it belongs to.
   *
   * The items are built when the menu opens: the component closes the menu
   * before running the picked action, so reading `menu` from the action would
   * see `null`.
   */
  let menu = $state<{ x: number; y: number; items: MenuItem[] } | null>(null);
  /** Note waiting for a correspondent to be picked. */
  let sending = $state<NoteItem | null>(null);
  /** Short confirmation after a successful send. */
  let notice = $state('');
  let noticeTimer: ReturnType<typeof setTimeout> | null = null;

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

  /** Contacts of the unified list as picker rows; the chat id is what a send writes to. */
  const targets = $derived(
    rosterEntries()
      .filter((r) => r.kind === 'contact')
      .map((r) => ({
        chatId: r.chatId ?? r.id,
        item: { id: r.chatId ?? r.id, title: r.name, subtitle: r.subtitle } as PickItem,
      }))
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

  /** The note as it goes into the chat: title, then text, blank lines dropped. */
  function noteText(note: NoteItem): string {
    return [note.title.trim(), note.body.trim()].filter(Boolean).join('\n\n');
  }

  function openMenu(note: NoteItem, x: number, y: number): void {
    menu = { x, y, items: buildMenu({ send: () => openSend(note) }) };
  }

  function openFromButton(note: NoteItem, event: MouseEvent): void {
    event.stopPropagation();
    const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
    openMenu(note, rect.left, rect.bottom);
  }

  function openSend(note: NoteItem): void {
    menu = null;
    if (!noteText(note)) return;
    sending = note;
    // The contact list may be stale: the section can be opened before Chat.
    void loadRoster(true);
  }

  function flash(message: string): void {
    notice = message;
    if (noticeTimer) clearTimeout(noticeTimer);
    noticeTimer = setTimeout(() => (notice = ''), 3000);
  }

  async function pick(item: PickItem): Promise<void> {
    const note = sending;
    const target = targets.find((t) => t.item.id === item.id);
    if (!note || !target) return;
    try {
      await sendMessage(target.chatId, noteText(note));
      sending = null;
      flash(i18n.t('Note sent to {name}', { name: item.title }));
    } catch (e) {
      warn('[notes] send failed:', e);
      notesState.error = formatError(e);
      sending = null;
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

  {#if notice}
    <p class="px-3 py-2 text-xs text-success border-b border-border">{notice}</p>
  {/if}

  <ScrollArea class="flex-1 min-h-0">
    {#if notesState.loading && !notesState.loaded}
      <p class="p-4 text-muted-foreground text-sm">{i18n.t('Loading notes...')}</p>
    {:else if visible.length === 0}
      <p class="p-4 text-muted-foreground text-sm italic">{i18n.t('No notes yet')}</p>
    {:else}
      <div class="p-2 space-y-1">
        {#each visible as note (note.id)}
          <div class="flex items-center rounded-md hover:bg-secondary transition-colors">
            <button
              type="button"
              onclick={() => (notesState.selectedId = note.id)}
              oncontextmenu={(e) => {
                e.preventDefault();
                openMenu(note, e.clientX, e.clientY);
              }}
              class="min-w-0 flex-1 text-left p-3 rounded-md {notesState.selectedId === note.id
                ? 'bg-secondary'
                : ''}"
            >
              <div class="flex items-center justify-between gap-2">
                <span class="font-medium truncate">{note.title || i18n.t('Untitled')}</span>
                <span class="text-xs text-muted-foreground shrink-0">{date(note.updated_at)}</span>
              </div>
              <div class="text-xs text-muted-foreground truncate mt-1">{preview(note)}</div>
            </button>
            <button
              type="button"
              aria-label={i18n.t('Note actions')}
              title={i18n.t('Note actions')}
              onclick={(e) => openFromButton(note, e)}
              class="shrink-0 px-2 py-3 text-muted-foreground hover:text-foreground"
            >
              ⋮
            </button>
          </div>
        {/each}
      </div>
    {/if}
  </ScrollArea>
</div>

{#if menu}
  <ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => (menu = null)} />
{/if}

{#if sending}
  <PickDialog
    title={i18n.t('Send note to')}
    items={targets.map((t) => t.item)}
    preview={noteText(sending)}
    emptyText={i18n.t('No contacts found')}
    busyText={i18n.t('Sending...')}
    onPick={pick}
    onClose={() => (sending = null)}
  />
{/if}
