// @vitest-environment happy-dom
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { render, screen } from '@testing-library/svelte';
import { tick } from 'svelte';
import ChatMain from './ChatMain.svelte';
import { chatsState } from '$lib/stores/chatsStore.svelte';
import { statusState } from '$lib/stores/statusStore.svelte';
import { getChatMessages } from '$lib/status/messaging';
import { scenarioLog } from '$lib/utils/scenario';

vi.mock('$lib/status/messaging', () => ({
  getChatMessages: vi.fn(),
  sendChatMessage: vi.fn(),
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
