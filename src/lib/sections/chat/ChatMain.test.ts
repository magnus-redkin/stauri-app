// @vitest-environment happy-dom
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { render, screen, fireEvent, within } from '@testing-library/svelte';
import { tick } from 'svelte';
import ChatMain from './ChatMain.svelte';
import { chatsState } from '$lib/stores/chatsStore.svelte';
import { statusState } from '$lib/stores/statusStore.svelte';
import { feedsState } from '$lib/stores/feedsStore.svelte';
import { getChatMessages } from '$lib/status/messaging';
import { sendMessage, listMessages, editMessage, deleteMessage } from '$lib/chat/api';
import { scenarioLog } from '$lib/utils/scenario';

vi.mock('$lib/status/messaging', () => ({
  getChatMessages: vi.fn(),
  isReply: (m: any) => !!m?.responseTo,
}));

// The domain boundary: send, edit and delete go through the messaging commands.
vi.mock('$lib/chat/api', () => ({
  listMessages: vi.fn(),
  sendMessage: vi.fn(),
  addMembers: vi.fn(),
  editMessage: vi.fn(),
  deleteMessage: vi.fn(),
}));

/** The sent message as the domain command returns it (no id: local echo). */
function sentMessage(channelId: string, text: string): any {
  return {
    id: '',
    channel_id: channelId,
    sender: ME,
    content: text,
    timestamp_ms: 0,
    delivered: false,
    from_self: true,
    edited: false,
  };
}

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
    vi.mocked(sendMessage).mockReset();
    vi.mocked(editMessage).mockReset();
    vi.mocked(deleteMessage).mockReset();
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
    // happy-dom has no window.confirm; deletions are confirmed by a dialog now.
  });

  afterEach(() => {
    chatsState.selected = null;
    chatsState.items = [];
  });

  it('own message: copy, select, send, edit, delete', async () => {
    render(ChatMain);
    await settle();
    await openMenu('mine');
    const items = screen.getAllByRole('menuitem').map((b) => b.textContent?.trim());
    expect(items).toEqual(['Copy', 'Select', 'Send', 'Edit', 'Delete']);
  });

  it("someone else's message: no edit, delete offers the dialog", async () => {
    render(ChatMain);
    await settle();
    await openMenu('theirs');
    const items = screen.getAllByRole('menuitem').map((b) => b.textContent?.trim());
    expect(items).toEqual(['Copy', 'Select', 'Send', 'Delete']);
  });

  it('Select draws a frame around the message', async () => {
    render(ChatMain);
    await settle();
    await openMenu('mine');
    await fireEvent.click(screen.getByRole('menuitem', { name: 'Select' }));
    await settle();
    const bubble = screen.getByText('mine').closest('div.group') as HTMLElement;
    expect(bubble.className).toContain('ring-2');
    expect(bubble.className).toContain('ring-primary');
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
      id: '0x01',
      channel_id: '0xalice',
      sender: ME,
      content: 'mine, fixed',
      timestamp_ms: 1,
      delivered: false,
      from_self: true,
      edited: true,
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

    expect(editMessage).toHaveBeenCalledWith('0xalice', '0x01', 'mine, fixed');
    expect(sendMessage).not.toHaveBeenCalled();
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

  it('delete for everyone removes the message after ticking the box', async () => {
    vi.mocked(deleteMessage).mockResolvedValue(undefined);
    render(ChatMain);
    await settle();
    await openMenu('mine');
    await fireEvent.click(screen.getByRole('menuitem', { name: 'Delete' }));
    await settle();

    const dialog = screen.getByRole('dialog');
    await fireEvent.click(within(dialog).getByLabelText('Delete for everyone'));
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Delete' }));
    await settle();

    expect(deleteMessage).toHaveBeenCalledWith('0xalice', '0x01', true);
    expect(screen.queryByText('mine')).toBeNull();
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('delete for me hides a foreign message locally', async () => {
    vi.mocked(deleteMessage).mockResolvedValue(undefined);
    render(ChatMain);
    await settle();
    await openMenu('theirs');
    await fireEvent.click(screen.getByRole('menuitem', { name: 'Delete' }));
    await settle();

    // No remote deletion for someone else's message: no tick, only the answer.
    const dialog = screen.getByRole('dialog');
    expect(within(dialog).queryByRole('checkbox')).toBeNull();
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Delete' }));
    await settle();

    expect(deleteMessage).toHaveBeenCalledWith('0xalice', '0x02', false);
    expect(screen.queryByText('theirs')).toBeNull();
  });

  it('without the tick the message is only hidden on this device', async () => {
    vi.mocked(deleteMessage).mockResolvedValue(undefined);
    render(ChatMain);
    await settle();
    await openMenu('mine');
    await fireEvent.click(screen.getByRole('menuitem', { name: 'Delete' }));
    await settle();

    const dialog = screen.getByRole('dialog');
    expect(within(dialog).getByLabelText('Delete for everyone')).not.toBeChecked();
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Delete' }));
    await settle();

    expect(deleteMessage).toHaveBeenCalledWith('0xalice', '0x01', false);
  });

  it('Logos: the message menu offers neither Edit nor Delete', async () => {
    vi.mocked(listMessages).mockResolvedValue({
      messages: [{
        id: 'm1',
        channel_id: 'convo-1',
        sender: ME,
        content: 'logos mine',
        timestamp_ms: 1_700_000_000_000,
        delivered: false,
        from_self: true,
        edited: false,
      }],
      cursor: '',
    });
    chatsState.selected = {
      id: 'convo-1', name: 'Team', type: 'channel', backend: 'logos', canPost: true,
    } as any;
    render(ChatMain);
    await settle();
    await openMenu('logos mine');

    expect(screen.getByRole('menu')).toBeInTheDocument();
    expect(screen.queryByRole('menuitem', { name: 'Edit' })).toBeNull();
    expect(screen.queryByRole('menuitem', { name: 'Delete' })).toBeNull();
  });

  it('a declined confirmation deletes nothing', async () => {
    render(ChatMain);
    await settle();
    await openMenu('mine');
    await fireEvent.click(screen.getByRole('menuitem', { name: 'Delete' }));
    await settle();
    await fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    await settle();

    expect(deleteMessage).not.toHaveBeenCalled();
    expect(screen.getByText('mine')).toBeInTheDocument();
  });

  it('send: pick a chat, the message goes there with its author', async () => {
    vi.mocked(sendMessage).mockImplementation(async (id: string, text: string) => sentMessage(id, text));
    render(ChatMain);
    await settle();
    await openMenu('theirs');
    await fireEvent.click(screen.getByRole('menuitem', { name: 'Send' }));
    await settle();

    const dialog = screen.getByRole('dialog');
    // The current chat is not offered.
    expect(dialog.textContent).not.toContain('Alice');
    await fireEvent.click(screen.getByText('Bob'));
    await settle();

    const [to, text] = vi.mocked(sendMessage).mock.calls[0];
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
    vi.mocked(sendMessage).mockReset();
    vi.mocked(sendMessage).mockImplementation(async (id: string, text: string) => sentMessage(id, text));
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
    expect(sendMessage).not.toHaveBeenCalled();

    await fireEvent.keyDown(field, { key: 'Enter' });
    await settle();
    expect(sendMessage).toHaveBeenCalledWith('0xalice', 'line one', { communityId: '', responseTo: '' });
  });

  it('Logos: отправка идёт доменной командой только с текстом', async () => {
    vi.mocked(listMessages).mockResolvedValue({ messages: [], cursor: '' });
    chatsState.selected = {
      id: 'convo-1', name: 'Team', type: 'channel', backend: 'logos', canPost: true,
    } as any;
    render(ChatMain);
    await settle();
    const field = screen.getByPlaceholderText('Type a message...') as HTMLTextAreaElement;
    await fireEvent.input(field, { target: { value: 'logos hi' } });
    await fireEvent.keyDown(field, { key: 'Enter' });
    await settle();
    expect(sendMessage).toHaveBeenCalledWith('convo-1', 'logos hi', {
      communityId: '',
      responseTo: '',
    });
    expect(screen.getByText('logos hi')).toBeInTheDocument();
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

describe('ChatMain: external feed', () => {
  const URL = 'https://example.com/rss';

  beforeEach(() => {
    fetchMock.mockReset();
    fetchMock.mockResolvedValue(reply());
    statusState.backendRunning = true;
    chatsState.selected = {
      id: `feed:${URL}`,
      name: 'Channel row',
      type: 'external',
      sourceUrl: URL,
    } as any;
    feedsState.subscriptions.set(URL, {
      url: URL,
      title: 'My Channel',
      source: 'example.com',
      items: [
        {
          url: 'https://example.com/a',
          title: 'First line of the post',
          summary: 'First line of the post, then the rest',
          published_at: null,
        },
      ],
      fetchedAt: Date.now(),
      error: '',
      seen: [],
    });
  });

  afterEach(() => {
    feedsState.subscriptions.delete(URL);
    chatsState.selected = null;
  });

  it('heads every entry with the channel name, not the entry title', async () => {
    render(ChatMain);
    await settle();

    expect(screen.getByText('My Channel')).toBeInTheDocument();
    expect(screen.queryByText('First line of the post')).toBeNull();
  });

  it('opens on a click and folds back on the next one, without show-more links', async () => {
    render(ChatMain);
    await settle();

    expect(screen.queryByText('Show more')).toBeNull();
    expect(screen.queryByText('Show less')).toBeNull();

    await fireEvent.click(screen.getByRole('button', { expanded: false }));
    await settle();
    const open = screen.getByRole('button', { expanded: true });
    expect(open.textContent).toContain('First line of the post, then the rest');

    await fireEvent.click(open);
    await settle();
    expect(screen.getByRole('button', { expanded: false })).toBeInTheDocument();
  });
});
