import { describe, it, expect, vi, beforeEach } from 'vitest';
import {
  notesState,
  loadNotes,
  refreshNotes,
  saveNote,
  deleteNote,
  resetNotes,
  watchNotes,
  NEW_NOTE,
} from './notesStore.svelte';
import { statusState } from './statusStore.svelte';
import { notesList, notesRefresh, notesPut, notesRemove } from '$lib/notes/api';
import { listen } from '@tauri-apps/api/event';

vi.mock('$lib/notes/api', () => ({
  notesList: vi.fn(),
  notesRefresh: vi.fn(),
  notesPut: vi.fn(),
  notesRemove: vi.fn(),
}));

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn().mockResolvedValue(() => {}),
}));

vi.mock('./statusStore.svelte', () => ({
  statusState: { isLoggedIn: true },
}));

const NOTE = {
  id: 'n1',
  title: 'milk',
  body: '2 l',
  updated_at: 1700000000000,
  deleted: false,
  tags: ['Food'],
  color: 'green',
};

describe('notesStore', () => {
  beforeEach(() => {
    resetNotes();
    vi.clearAllMocks();
    (statusState as any).isLoggedIn = true;
    (notesList as any).mockResolvedValue([NOTE]);
    (notesRefresh as any).mockResolvedValue({ added: 0, community: '' });
    (notesPut as any).mockResolvedValue({ id: 'n2' });
    (notesRemove as any).mockResolvedValue({ id: 'n1' });
  });

  it('загружает заметки из ядра', async () => {
    await loadNotes();

    expect(notesState.notes).toEqual([NOTE]);
    expect(notesState.loaded).toBe(true);
    expect(notesState.error).toBe('');
  });

  it('не грузит заметки, если профиль не открыт', async () => {
    (statusState as any).isLoggedIn = false;

    await loadNotes();

    expect(notesList).not.toHaveBeenCalled();
    expect(notesState.notes).toEqual([]);
  });

  it('refreshNotes просит ядро обновиться и перечитывает список', async () => {
    await refreshNotes();

    expect(notesRefresh).toHaveBeenCalledTimes(1);
    expect(notesList).toHaveBeenCalledTimes(1);
    expect(notesState.notes).toEqual([NOTE]);
    expect(notesState.refreshing).toBe(false);
  });

  it('при ошибке обновления оставляет последнее известное состояние', async () => {
    notesState.notes = [NOTE];
    (notesRefresh as any).mockRejectedValue(new Error('offline'));

    await refreshNotes();

    expect(notesState.error).toContain('offline');
    // The local log was still read: the user sees the last known notes.
    expect(notesState.notes).toEqual([NOTE]);
  });

  it('saveNote передаёт поля в ядро и возвращает id', async () => {
    const id = await saveNote({ title: 'new', body: 'text', tags: ['a'], color: 'red' });

    expect(notesPut).toHaveBeenCalledWith({ title: 'new', body: 'text', tags: ['a'], color: 'red' });
    expect(id).toBe('n2');
    expect(notesList).toHaveBeenCalled();
  });

  it('saveNote возвращает null и записывает ошибку при отказе ядра', async () => {
    (notesPut as any).mockRejectedValue(new Error('no signed-in profile'));

    const id = await saveNote({ title: 'x' });

    expect(id).toBeNull();
    expect(notesState.error).toContain('no signed-in profile');
  });

  it('deleteNote удаляет через ядро и перечитывает список', async () => {
    const ok = await deleteNote('n1');

    expect(notesRemove).toHaveBeenCalledWith('n1');
    expect(ok).toBe(true);
    expect(notesList).toHaveBeenCalled();
  });

  it('resetNotes очищает состояние секции', () => {
    notesState.notes = [NOTE];
    notesState.selectedId = NEW_NOTE;
    notesState.query = 'milk';
    notesState.loaded = true;

    resetNotes();

    expect(notesState.notes).toEqual([]);
    expect(notesState.selectedId).toBe('');
    expect(notesState.query).toBe('');
    expect(notesState.loaded).toBe(false);
  });

  it('watchNotes перечитывает список по событию notes-changed', async () => {
    let handler: (() => void) | undefined;
    (listen as any).mockImplementation(async (event: string, cb: () => void) => {
      expect(event).toBe('notes-changed');
      handler = cb;
      return () => {};
    });

    watchNotes();
    await vi.waitFor(() => expect(handler).toBeDefined());
    handler?.();

    await vi.waitFor(() => expect(notesState.notes).toEqual([NOTE]));
    expect(notesList).toHaveBeenCalled();
  });
});
