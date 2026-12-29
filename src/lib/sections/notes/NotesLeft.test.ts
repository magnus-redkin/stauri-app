// @vitest-environment happy-dom
import { describe, it, expect, beforeEach } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/svelte';
import NotesLeft from './NotesLeft.svelte';
import { notesState, NEW_NOTE } from '$lib/stores/notesStore.svelte';

describe('NotesLeft', () => {
  beforeEach(() => {
    notesState.notes = [
      {
        id: 'n1',
        title: 'milk',
        body: '2 l',
        updated_at: 1700000000000,
        deleted: false,
        tags: ['Food'],
        color: 'green',
      },
      {
        id: 'n-deleted',
        title: 'gone',
        body: '',
        updated_at: 1,
        deleted: true,
        tags: [],
        color: '',
      },
    ];
    notesState.query = '';
    notesState.selectedId = '';
    notesState.loading = false;
    notesState.loaded = true;
  });

  it('показывает живые заметки и скрывает надгробия', () => {
    render(NotesLeft, { props: {} });

    expect(screen.getByText('milk')).toBeInTheDocument();
    expect(screen.queryByText('gone')).not.toBeInTheDocument();
  });

  it('фильтрует по поиску', async () => {
    render(NotesLeft, { props: {} });

    const input = screen.getByPlaceholderText('Search notes');
    await fireEvent.input(input, { target: { value: 'zzz' } });

    expect(screen.queryByText('milk')).not.toBeInTheDocument();
    expect(screen.getByText('No notes yet')).toBeInTheDocument();
  });

  it('выбирает заметку и открывает черновик новой', async () => {
    render(NotesLeft, { props: {} });

    await fireEvent.click(screen.getByText('milk'));
    expect(notesState.selectedId).toBe('n1');

    await fireEvent.click(screen.getByText('New note'));
    expect(notesState.selectedId).toBe(NEW_NOTE);
  });
});
