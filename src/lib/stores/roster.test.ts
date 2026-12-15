import { describe, it, expect, beforeEach } from 'vitest';
import { chatsState } from './chatsStore.svelte';
import { contactsState } from './contactsStore.svelte';
import { rosterEntries, secondLine, clipMessage, SNIPPET_LENGTH } from './roster.svelte';

const MUTUAL = {
  id: '0xaaaa',
  alias: 'alice',
  contactRequestLocalState: 2,
  contactRequestRemoteState: 3,
};
const PENDING = {
  id: '0xbbbb',
  alias: 'bob',
  contactRequestLocalState: 0,
  contactRequestRemoteState: 3,
};
const BLOCKED = {
  id: '0xcccc',
  alias: 'carol',
  contactRequestLocalState: 2,
  contactRequestRemoteState: 3,
  blocked: true,
};

beforeEach(() => {
  contactsState.items = [];
  chatsState.items = [];
});

describe('roster', () => {
  it('lists mutual contacts and channels, and leaves requests and blocked contacts out', () => {
    contactsState.items = [MUTUAL, PENDING, BLOCKED];
    chatsState.items = [
      { id: '0xeeee', name: 'Team', type: 'community', lastMessage: 'hello there' } as any,
      { id: 'feed:https://x', name: 'Feed', type: 'external' } as any,
    ];

    const rows = rosterEntries();

    expect(rows.map((r) => r.name)).toEqual(['alice', 'Team']);
    expect(rows[1].lastMessage).toBe('hello there');
  });

  it('sorts by name, ignoring case', () => {
    contactsState.items = [MUTUAL, { ...MUTUAL, id: '0xdddd', alias: 'Zoe' }];
    expect(rosterEntries().map((r) => r.name)).toEqual(['alice', 'Zoe']);
  });

  it('brief shows the community or the shortened key, full shows the last message', () => {
    contactsState.items = [MUTUAL];
    chatsState.items = [
      { id: '0xeeee', name: 'Team', type: 'community', communityName: 'Logos', lastMessage: 'hi' } as any,
    ];
    const rows = rosterEntries();
    const contact = rows.find((r) => r.kind === 'contact')!;
    const channel = rows.find((r) => r.kind === 'channel')!;

    expect(secondLine(contact, 'brief')).toBe('0xaaaa…');
    expect(secondLine(contact, 'full')).toBe('');
    expect(secondLine(channel, 'brief')).toBe('Logos');
    expect(secondLine(channel, 'full')).toBe('hi');
  });

  it('clips the last message to 50 characters and flattens newlines', () => {
    const long = `first line\n${'x'.repeat(80)}`;
    const clipped = clipMessage(long);

    expect([...clipped]).toHaveLength(SNIPPET_LENGTH);
    expect(clipped.endsWith('…')).toBe(true);
    expect(clipped).not.toContain('\n');
    expect(clipMessage('short one')).toBe('short one');
    expect(clipMessage(undefined)).toBe('');
  });
});
