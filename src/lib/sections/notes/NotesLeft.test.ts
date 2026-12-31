// @vitest-environment happy-dom
import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/svelte';
import NotesLeft from './NotesLeft.svelte';
import { notesState, NEW_NOTE } from '$lib/stores/notesStore.svelte';
import { refreshLogosStatus } from '$lib/logos/client';
import { notesLogosAddDevice } from '$lib/notes/api';

vi.mock('$lib/logos/client', () => ({
  refreshLogosStatus: vi.fn(),
}));
vi.mock('$lib/notes/api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('$lib/notes/api')>();
  return { ...actual, notesLogosAddDevice: vi.fn() };
});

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

  it('панель устройств: адрес этого устройства и добавление другого', async () => {
    vi.mocked(refreshLogosStatus).mockResolvedValue({
      address: 'ab'.repeat(32),
      installation: 'inst',
      preset: 'logos.test',
      profile_dir: '/tmp',
    });
    vi.mocked(notesLogosAddDevice).mockResolvedValue(undefined);
    render(NotesLeft, { props: {} });

    await fireEvent.click(screen.getByRole('button', { name: 'Devices' }));
    expect(await screen.findByText('ab'.repeat(32))).toBeInTheDocument();

    const field = screen.getByLabelText('Other device Logos address');
    await fireEvent.input(field, { target: { value: 'cd'.repeat(32) } });
    await fireEvent.click(screen.getByRole('button', { name: 'Add' }));
    await vi.waitFor(() => expect(notesLogosAddDevice).toHaveBeenCalledWith('cd'.repeat(32)));
    expect(await screen.findByText('Device added')).toBeInTheDocument();
  });

  it('без открытого клиента Logos панель устройств это сообщает', async () => {
    vi.mocked(refreshLogosStatus).mockResolvedValue(null);
    render(NotesLeft, { props: {} });

    await fireEvent.click(screen.getByRole('button', { name: 'Devices' }));
    expect(await screen.findByText('The Logos client is not open')).toBeInTheDocument();
  });

  it('выбирает заметку и открывает черновик новой', async () => {
    render(NotesLeft, { props: {} });

    await fireEvent.click(screen.getByText('milk'));
    expect(notesState.selectedId).toBe('n1');

    await fireEvent.click(screen.getByText('New note'));
    expect(notesState.selectedId).toBe(NEW_NOTE);
  });
});
