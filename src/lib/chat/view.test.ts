import { describe, it, expect } from 'vitest';
import { channelTitle, channelToChatItem, messageToView, shortAddress, isLogosChat } from './view';
import type { DomainChannel, DomainMessage } from './api';

function channel(overrides: Partial<DomainChannel> = {}): DomainChannel {
  return {
    id: 'c1',
    backend: 'logos',
    kind: 'group',
    title: 'Team',
    description: 'desc',
    members: ['0xme', '0xpeer'],
    live: true,
    history_only: false,
    active: true,
    muted: false,
    unread_count: 0,
    community_id: null,
    ...overrides,
  };
}

describe('chat view mapping', () => {
  it('сокращает адрес Logos для показа', () => {
    expect(shortAddress('0x1234567890abcdef1234567890abcdef')).toBe('0x123456…cdef');
    expect(shortAddress('0x1234')).toBe('0x1234');
  });

  it('заголовок группы — её имя, direct — адрес собеседника', () => {
    expect(channelTitle(channel())).toBe('Team');
    const direct = channel({
      kind: 'direct',
      title: '',
      members: ['0xme0000000000000000000000000000', '0xpeer000000000000000000000000000'],
    });
    expect(channelTitle(direct, '0xme0000000000000000000000000000')).toBe('0xpeer00…0000');
    expect(channelTitle(channel({ kind: 'direct', title: '', members: [] }))).toBe('Direct chat');
    expect(channelTitle(channel({ title: '' }))).toBe('Group');
  });

  it('группа Logos становится строкой списка, direct — direct-строкой', () => {
    const group = channelToChatItem(channel());
    expect(group).toMatchObject({
      id: 'c1',
      name: 'Team',
      type: 'channel',
      backend: 'logos',
      canPost: true,
    });
    const direct = channelToChatItem(channel({ kind: 'direct', title: '', members: ['0xp'] }));
    expect(direct.type).toBe('direct');
    expect(direct.address).toBe('0xp');
    const peer = channelToChatItem(
      channel({ kind: 'direct', title: '', members: ['0xme', '0xpeer'] }),
      '0xme'
    );
    expect(peer.address).toBe('0xpeer');
    expect(group.address).toBeUndefined();
    expect(isLogosChat(direct)).toBe(true);
    // history_only: readable, not postable.
    const historyOnly = channelToChatItem(
      channel({ live: false, history_only: true, unread_count: 2 })
    );
    expect(historyOnly.canPost).toBe(false);
    expect(historyOnly.unreadCount).toBe(2);
  });

  it('сообщение домена ложится в форму ленты', () => {
    const own: DomainMessage = {
      id: 'm1',
      channel_id: 'c1',
      sender: '0xme',
      content: 'hi',
      timestamp_ms: 1_700_000_000_000,
      delivered: true,
      from_self: true,
      edited: false,
    };
    const ownView = messageToView(own);
    expect(ownView).toMatchObject({
      id: 'm1',
      chatId: 'c1',
      from: 'me',
      text: 'hi',
      timestamp: 1_700_000_000,
      outgoingStatus: 'delivered',
      delivered: true,
    });

    const incoming: DomainMessage = {
      ...own,
      id: 'm2',
      sender: '0xpeer',
      from_self: false,
      delivered: false,
    };
    const incomingView = messageToView(incoming);
    expect(incomingView.from).toBe('0xpeer');
    expect(incomingView.outgoingStatus).toBe('');
    expect(incomingView.editedAt).toBe(0);

    // An edited message carries a non-zero marker the feed shows as "edited".
    expect(messageToView({ ...own, edited: true }).editedAt).toBeGreaterThan(0);
  });
});
