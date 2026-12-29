/**
 * Notes store: the notes of the signed-in profile and their core-module actions.
 *
 * The core module keeps the notes current on its own: the section calls
 * {@link refreshNotes} on open (the module flushes the outbox, asks the mailserver
 * for history and reads every page), and the Rust watcher emits `notes-changed`
 * when a live message or a write changed something. There is no sync button.
 */
import { listen } from '@tauri-apps/api/event';
import { notesList, notesPut, notesRefresh, notesRemove, type NoteInput, type NoteItem } from '$lib/notes/api';
import { statusState } from '$lib/stores/statusStore.svelte';
import { formatError } from '$lib/utils/errors';
import { warn } from '$lib/utils/log';

/** Sentinel of the editor for a note not saved yet. */
export const NEW_NOTE = '__new__';

export const notesState = $state({
  /** Every note returned by the core, tombstones included. */
  notes: [] as NoteItem[],
  loaded: false,
  loading: false,
  refreshing: false,
  error: '',
  /** `''` — no note open, {@link NEW_NOTE} — a new draft, otherwise a note id. */
  selectedId: '',
  /** Search text shared by the list. */
  query: '',
});

/** Reads the notes of the signed-in profile from the core. */
export async function loadNotes(): Promise<void> {
  if (!statusState.isLoggedIn) return;
  notesState.loading = true;
  try {
    notesState.notes = await notesList();
    notesState.loaded = true;
  } catch (e) {
    notesState.error = formatError(e);
    warn('[notes] load failed:', e);
  } finally {
    notesState.loading = false;
  }
}

let refreshing: Promise<void> | null = null;

/**
 * Brings the notes up to date: flushes the outbox, pulls history and reloads the
 * list. Concurrent calls share one request.
 */
export async function refreshNotes(): Promise<void> {
  if (!statusState.isLoggedIn) return;
  if (refreshing) return refreshing;
  refreshing = (async () => {
    notesState.refreshing = true;
    try {
      await notesRefresh();
      notesState.error = '';
    } catch (e) {
      // Offline or no messenger: the local log is still the last known state.
      notesState.error = formatError(e);
      warn('[notes] refresh failed:', e);
    } finally {
      notesState.refreshing = false;
      await loadNotes();
      refreshing = null;
    }
  })();
  return refreshing;
}

/**
 * Saves a note through the core module and reloads the list.
 *
 * @param input - Note fields; an empty `id` creates a new note.
 * @returns The saved note id, or `null` when the save failed.
 */
export async function saveNote(input: NoteInput): Promise<string | null> {
  try {
    const saved = await notesPut(input);
    notesState.error = '';
    await loadNotes();
    return saved?.id ?? null;
  } catch (e) {
    notesState.error = formatError(e);
    return null;
  }
}

/**
 * Deletes a note through the core module and reloads the list.
 *
 * @param id - Note id.
 * @returns Whether the delete was accepted.
 */
export async function deleteNote(id: string): Promise<boolean> {
  try {
    await notesRemove(id);
    notesState.error = '';
    await loadNotes();
    return true;
  } catch (e) {
    notesState.error = formatError(e);
    return false;
  }
}

let listening: Promise<void> | null = null;

/** Listens for core change events once; `notes-changed` reloads the list. */
export function watchNotes(): void {
  if (listening) return;
  listening = listen('notes-changed', () => {
    if (statusState.isLoggedIn) void loadNotes();
  })
    .then(() => undefined)
    .catch((e) => {
      listening = null;
      warn('[notes] cannot listen for changes:', e);
    });
}

/** Clears the section state on sign-out; the next profile has its own notes. */
export function resetNotes(): void {
  notesState.notes = [];
  notesState.loaded = false;
  notesState.loading = false;
  notesState.refreshing = false;
  notesState.error = '';
  notesState.selectedId = '';
  notesState.query = '';
}
