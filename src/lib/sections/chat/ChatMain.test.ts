// @vitest-environment happy-dom
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/svelte';
import { tick } from 'svelte';
import ChatMain from './ChatMain.svelte';
import { chatsState } from '$lib/stores/chatsStore.svelte';
import { statusState } from '$lib/stores/statusStore.svelte';
import {
  getChatMessages,
  sendChatMessage,
  editMessage,
  deleteMessageForEveryone,
  deleteMessageForMe,
} from '$lib/status/messaging';
import { scenarioLog } from '$lib/utils/scenario';

vi.mock('$lib/status/messaging', () => ({
  getChatMessages: vi.fn(),
  sendChatMessage: vi.fn(),
  editMessage: vi.fn(),
  deleteMessageForEveryone: vi.fn(),
  deleteMessageForMe: vi.fn(),
  isReply: (m: any) => !!m?.responseTo,
}));

vi.mock('$lib/status/akk', () => ({
  pendingJoinRequests: vi.fn().mockResolvedValue([]),
  acceptJoinRequest: vi.fn(),
  declineJoinRequest: vi.fn(),
}));

vi.mock('$lib/utils/scenario', () => ({
  scenarioLog: vi.fn(),
  short: (s: string) => String(s).slice(0, 8),
}));

const fetchMock = vi.mocked(getChatMessages);

/** A message as the node returns it. */
function msg(id: string, clock: number, text: string) {
  return { id, clock, text, from: '0xother', contentType: 1 };
}

/** The node returns newest first; the reply shape is `{ messages }`. */
function reply(...messages: any[]) {
  return { messages } as any;
}

/** Lets resolved promises and Svelte effects run. */
async function settle() {
  for (let i = 0; i < 5; i++) {
    await Promise.resolve();
    await tick();
  }
}

const ALICE = { id: '0xalice', name: 'Alice', type: 'direct' } as any;
const BOB = { id: '0xbob', name: 'Bob', type: 'direct' } as any;

describe('ChatMain: background updates do not reload the feed', () => {
  beforeEach(() => {
    fetchMock.mockReset();
    vi.mocked(scenarioLog).mockClear();
    statusState.backendRunning = true;
    statusState.publicKey = '0xme';
    chatsState.contacts = [];
    chatsState.communities = [];
    chatsState.selected = ALICE;
  });

  afterEach(() => {
    chatsState.selected = null;
    vi.useRealTimers();
  });

  it('a contact update (same id, new object) neither refetches nor blanks the feed', async () => {
    fetchMock.mockResolvedValue(reply(msg('m2', 2, 'second'), msg('m1', 1, 'first')));
    render(ChatMain);
    await settle();
    expect(screen.getByText('second')).toBeInTheDocument();
    expect(fetchMock).toHaveBeenCalledTimes(1);

    // What applyContacts does on every contact update from a signal.
    chatsState.selected = { ...ALICE, name: 'Alice (renamed)' };
    await settle();

    expect(fetchMock).toHaveBeenCalledTimes(1);
    expect(screen.queryByText('Loading messages...')).toBeNull();
    expect(screen.getByText('second')).toBeInTheDocument();
  });

  it('opening another chat loads its history', async () => {
    fetchMock.mockResolvedValueOnce(reply(msg('a1', 1, 'from alice')));
    fetchMock.mockResolvedValueOnce(reply(msg('b1', 1, 'from bob')));
    render(ChatMain);
    await settle();

    chatsState.selected = BOB;
    await settle();

    expect(fetchMock).toHaveBeenCalledTimes(2);
    expect(fetchMock).toHaveBeenLastCalledWith('0xbob');
    expect(screen.getByText('from bob')).toBeInTheDocument();
    expect(screen.queryByText('from alice')).toBeNull();
  });

  it("a late reply for the previous chat does not overwrite the open one", async () => {
    let resolveAlice!: (v: any) => void;
    fetchMock.mockImplementationOnce(() => new Promise((r) => (resolveAlice = r)));
    fetchMock.mockResolvedValueOnce(reply(msg('b1', 1, 'from bob')));
    render(ChatMain);
    await settle();

    chatsState.selected = BOB;
    await settle();
    resolveAlice(reply(msg('a1', 1, 'from alice')));
    await settle();

    expect(screen.getByText('from bob')).toBeInTheDocument();
    expect(screen.queryByText('from alice')).toBeNull();
  });

  it('the 10 s poll leaves an unchanged history alone', async () => {
    vi.useFakeTimers();
    // Newest first, as the node returns it: the old comparison took the reply's
    // last item (the oldest) for the newest and replaced the feed on every poll.
    fetchMock.mockResolvedValue(reply(msg('m2', 2, 'second'), msg('m1', 1, 'first')));
    render(ChatMain);
    await vi.advanceTimersByTimeAsync(0);
    await settle();

    await vi.advanceTimersByTimeAsync(10_000);
    await settle();

    expect(fetchMock).toHaveBeenCalledTimes(2);
    const reloads = vi.mocked(scenarioLog).mock.calls.filter((c) => c[1] === 'poll-reloaded');
    expect(reloads).toHaveLength(0);
  });

  it('the poll picks up a new message', async () => {
    vi.useFakeTimers();
    fetchMock.mockResolvedValueOnce(reply(msg('m1', 1, 'first')));
    fetchMock.mockResolvedValueOnce(reply(msg('m2', 2, 'second'), msg('m1', 1, 'first')));
    render(ChatMain);
    await vi.advanceTimersByTimeAsync(0);
    await settle();

    await vi.advanceTimersByTimeAsync(10_000);
    await settle();

    expect(screen.getByText('second')).toBeInTheDocument();
    expect(screen.getByText('first')).toBeInTheDocument();
  });
});

const ME = '0x04' + 'a'.repeat(128);
const OTHER = '0x04' + 'b'.repeat(128);

/** Opens the menu of the message with this text through its "⋯" button. */
async function openMenu(text: string) {
  const bubble = screen.getByText(text).closest('div.group') as HTMLElement;
  const button = bubble.querySelector('button[aria-label="Message actions"]') as HTMLElement;
  await fireEvent.click(button);
  await settle();
}

describe('ChatMain: message menu', () => {
  beforeEach(() => {
    fetchMock.mockReset();
    vi.mocked(sendChatMessage).mockReset();
    vi.mocked(editMessage).mockReset();
    vi.mocked(deleteMessageForEveryone).mockReset();
    vi.mocked(deleteMessageForMe).mockReset();
    statusState.backendRunning = true;
    statusState.publicKey = ME;
    chatsState.contacts = [];
    chatsState.communities = [];
    chatsState.items = [ALICE, BOB];
    chatsState.selected = ALICE;
    fetchMock.mockResolvedValue(
      reply(
        { id: '0x02', clock: 2, text: 'theirs', from: OTHER, contentType: 1 },
        { id: '0x01', clock: 1, text: 'mine', from: ME, contentType: 1 }
      )
    );
    // happy-dom has no window.confirm; the component asks before deleting.
    window.confirm = vi.fn(() => true);
  });

  afterEach(() => {
    chatsState.selected = null;
    chatsState.items = [];
  });

  it('own message: edit, copy, forward, delete for everyone', async () => {
    render(ChatMain);
    await settle();
    await openMenu('mine');
    const items = screen.getAllByRole('menuitem').map((b) => b.textContent?.trim());
    expect(items).toEqual(['Edit', 'Copy', 'Forward', 'Delete']);
  });

  it("someone else's message: no edit, delete only for me", async () => {
    render(ChatMain);
    await settle();
    await openMenu('theirs');
    const items = screen.getAllByRole('menuitem').map((b) => b.textContent?.trim());
    expect(items).toEqual(['Copy', 'Forward', 'Delete for me']);
  });

  it('right click opens the same menu', async () => {
    render(ChatMain);
    await settle();
    const bubble = screen.getByText('mine').closest('div.group') as HTMLElement;
    await fireEvent.contextMenu(bubble, { clientX: 10, clientY: 10 });
    await settle();
    expect(screen.getByRole('menu')).toBeInTheDocument();
  });

  it('edit puts the text back into the composer and saves through editMessage', async () => {
    vi.mocked(editMessage).mockResolvedValue({
      result: { messages: [{ id: '0x01', clock: 1, text: 'mine, fixed', from: ME, contentType: 1, editedAt: 5 }] },
    });
    render(ChatMain);
    await settle();
    await openMenu('mine');
    await fireEvent.click(screen.getByRole('menuitem', { name: 'Edit' }));
    await settle();

    const field = screen.getByPlaceholderText('Type a message...') as HTMLTextAreaElement;
    expect(field.value).toBe('mine');
    expect(screen.getByText('Editing')).toBeInTheDocument();

    await fireEvent.input(field, { target: { value: 'mine, fixed' } });
    await fireEvent.keyDown(field, { key: 'Enter' });
    await settle();

    expect(editMessage).toHaveBeenCalledWith('0x01', 'mine, fixed');
    expect(sendChatMessage).not.toHaveBeenCalled();
    expect(screen.getByText('mine, fixed')).toBeInTheDocument();
    expect(screen.getByText('edited')).toBeInTheDocument();
    expect(field.value).toBe('');
  });

  it('a failed edit keeps the typed text', async () => {
    vi.mocked(editMessage).mockRejectedValue(new Error('nope'));
    render(ChatMain);
    await settle();
    await openMenu('mine');
    await fireEvent.click(screen.getByRole('menuitem', { name: 'Edit' }));
    await settle();
    const field = screen.getByPlaceholderText('Type a message...') as HTMLTextAreaElement;
    await fireEvent.input(field, { target: { value: 'typed' } });
    await fireEvent.keyDown(field, { key: 'Enter' });
    await settle();
    expect(field.value).toBe('typed');
    expect(screen.getByText('Editing')).toBeInTheDocument();
  });

  it('delete for everyone removes the message after a confirmation', async () => {
    vi.mocked(deleteMessageForEveryone).mockResolvedValue({});
    render(ChatMain);
    await settle();
    await openMenu('mine');
    await fireEvent.click(screen.getByRole('menuitem', { name: 'Delete' }));
    await settle();
    expect(deleteMessageForEveryone).toHaveBeenCalledWith('0x01');
    expect(screen.queryByText('mine')).toBeNull();
  });

  it('delete for me hides a foreign message locally', async () => {
    vi.mocked(deleteMessageForMe).mockResolvedValue({});
    render(ChatMain);
    await settle();
    await openMenu('theirs');
    await fireEvent.click(screen.getByRole('menuitem', { name: 'Delete for me' }));
    await settle();
    expect(deleteMessageForMe).toHaveBeenCalledWith('0xalice', '0x02');
    expect(screen.queryByText('theirs')).toBeNull();
  });

  it('a declined confirmation deletes nothing', async () => {
    vi.mocked(window.confirm).mockReturnValue(false);
    render(ChatMain);
    await settle();
    await openMenu('mine');
    await fireEvent.click(screen.getByRole('menuitem', { name: 'Delete' }));
    await settle();
    expect(deleteMessageForEveryone).not.toHaveBeenCalled();
    expect(screen.getByText('mine')).toBeInTheDocument();
  });

  it('forward: pick a chat, the message goes there with its author', async () => {
    vi.mocked(sendChatMessage).mockResolvedValue({});
    render(ChatMain);
    await settle();
    await openMenu('theirs');
    await fireEvent.click(screen.getByRole('menuitem', { name: 'Forward' }));
    await settle();

    const dialog = screen.getByRole('dialog');
    // The current chat is not offered.
    expect(dialog.textContent).not.toContain('Alice');
    await fireEvent.click(screen.getByText('Bob'));
    await settle();

    const [to, text] = vi.mocked(sendChatMessage).mock.calls[0];
    expect(to).toBe('0xbob');
    // The header names the chat the message came from, then its author.
    expect(text.split('\n')[0]).toMatch(/^↪ Forwarded from Alice · /);
    expect(text.split('\n').slice(1).join('\n')).toBe('theirs');
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('records the node flags as deleted are not shown', async () => {
    fetchMock.mockResolvedValue(
      reply(
        { id: '0x02', clock: 2, text: 'gone', from: OTHER, contentType: 1, deleted: true },
        { id: '0x01', clock: 1, text: 'kept', from: ME, contentType: 1 }
      )
    );
    render(ChatMain);
    await settle();
    expect(screen.getByText('kept')).toBeInTheDocument();
    expect(screen.queryByText('gone')).toBeNull();
  });
});

describe('ChatMain: composer', () => {
  beforeEach(() => {
    fetchMock.mockReset();
    fetchMock.mockResolvedValue(reply());
    vi.mocked(sendChatMessage).mockReset();
    vi.mocked(sendChatMessage).mockResolvedValue({});
    statusState.backendRunning = true;
    statusState.publicKey = ME;
    chatsState.selected = ALICE;
  });

  afterEach(() => {
    chatsState.selected = null;
  });

  it('Shift+Enter breaks the line, Enter sends', async () => {
    render(ChatMain);
    await settle();
    const field = screen.getByPlaceholderText('Type a message...') as HTMLTextAreaElement;
    expect(field.tagName).toBe('TEXTAREA');
    await fireEvent.input(field, { target: { value: 'line one' } });
    await fireEvent.keyDown(field, { key: 'Enter', shiftKey: true });
    await settle();
    expect(sendChatMessage).not.toHaveBeenCalled();

    await fireEvent.keyDown(field, { key: 'Enter' });
    await settle();
    expect(sendChatMessage).toHaveBeenCalledWith('0xalice', 'line one', '', '');
  });

  it('two unsaved messages in a row do not collide on their keys', async () => {
    render(ChatMain);
    await settle();
    const field = screen.getByPlaceholderText('Type a message...') as HTMLTextAreaElement;
    for (const text of ['one', 'two']) {
      await fireEvent.input(field, { target: { value: text } });
      await fireEvent.keyDown(field, { key: 'Enter' });
      await settle();
    }
    expect(screen.getByText('one')).toBeInTheDocument();
    expect(screen.getByText('two')).toBeInTheDocument();
  });
});
