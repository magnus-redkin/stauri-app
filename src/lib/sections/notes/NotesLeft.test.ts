// @vitest-environment happy-dom
import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';
import NotesLeft from './NotesLeft.svelte';
import { notesState, NEW_NOTE } from '$lib/stores/notesStore.svelte';
import { contactsState } from '$lib/stores/contactsStore.svelte';
import { chatsState } from '$lib/stores/chatsStore.svelte';

const sendMessage = vi.fn();
vi.mock('$lib/chat/api', () => ({
  sendMessage: (...args: unknown[]) => sendMessage(...args),
}));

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
    notesState.error = '';
    contactsState.items = [
      {
        id: '0xaaaa',
        alias: 'alice',
        contactRequestLocalState: 2,
        contactRequestRemoteState: 3,
      },
    ];
    chatsState.items = [];
    sendMessage.mockReset();
    sendMessage.mockResolvedValue({ id: 'm1' });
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

  it('отправляет заметку контакту из меню по правой кнопке', async () => {
    render(NotesLeft, { props: {} });

    await fireEvent.contextMenu(screen.getByText('milk'));
    await fireEvent.click(screen.getByText('Send'));

    expect(screen.getByRole('dialog', { name: 'Send note to' })).toBeInTheDocument();
    await fireEvent.click(screen.getByText('alice'));

    await waitFor(() => expect(sendMessage).toHaveBeenCalledWith('0xaaaa', 'milk\n\n2 l'));
    await waitFor(() => expect(document.body.textContent).toContain('Note sent to'));
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });

  it('открывает то же меню кнопкой «⋮» и показывает ошибку отправки', async () => {
    sendMessage.mockRejectedValueOnce(new Error('offline'));
    render(NotesLeft, { props: {} });

    await fireEvent.click(screen.getByRole('button', { name: 'Note actions' }));
    await fireEvent.click(screen.getByText('Send'));
    await fireEvent.click(screen.getByText('alice'));

    await waitFor(() => expect(sendMessage).toHaveBeenCalled());
    await waitFor(() => expect(notesState.error).toBe('offline'));
  });

  it('в списке выбора есть и Logos-корреспондент', async () => {
    chatsState.items = [
      {
        id: 'convo-1',
        name: '0x1234…abcd',
        lastMessage: '',
        type: 'direct',
        backend: 'logos',
        address: '0x1234567890abcdef1234567890abcdef1234567890abcdef1234567890abcd',
      } as any,
    ];
    render(NotesLeft, { props: {} });

    await fireEvent.contextMenu(screen.getByText('milk'));
    await fireEvent.click(screen.getByText('Send'));

    await fireEvent.click(screen.getByText('0x1234…abcd'));
    await waitFor(() => expect(sendMessage).toHaveBeenCalledWith('convo-1', 'milk\n\n2 l'));
  });
});
