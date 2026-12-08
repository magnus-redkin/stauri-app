import { describe, it, expect, vi, beforeEach } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import {
  notesTransport,
  rememberNotesCommunity,
  resetNotesTransport,
  withoutNotesTransport,
} from './notesTransport';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

// Ids as they appear in a real chat list log.
const TOPIC = '0xe78e64d0c18f38706ea580a82da57ae0c4bcba8a51f1d81b389fe348cc2876a3';
const NOTES = '0x0358b8fe0cdc42d25578ae25345b9cdae693576615b9c8d8ac28459f5095f44af0';
const OTHER = '0x02aaaa';

const previews = [
  { id: TOPIC, name: TOPIC },
  { id: `${NOTES}a9e250a7-b4d4-4099-92ea-2c1494a748f0`, name: 'general', communityId: NOTES },
  { id: `${OTHER}uuid`, name: 'general', communityId: OTHER },
  { id: '0x04bob', name: 'Bob' },
];
const communities: any[] = [{ id: NOTES, name: 'Notes' }, { id: OTHER, name: 'Status' }];

describe('withoutNotesTransport', () => {
  it('hides the pointer chat, the notes community and its channel — nothing else', () => {
    const out = withoutNotesTransport(previews, communities, { topic: TOPIC, community: NOTES });
    expect(out.previews.map((p) => p.name)).toEqual(['general', 'Bob']);
    expect(out.previews[0].communityId).toBe(OTHER);
    expect(out.communities.map((c) => c.name)).toEqual(['Status']);
  });

  it('before the community is known only the pointer chat is hidden', () => {
    const out = withoutNotesTransport(previews, communities, { topic: TOPIC, community: null });
    expect(out.previews).toHaveLength(3);
    expect(out.communities).toHaveLength(2);
  });

  it('ids match regardless of case', () => {
    const out = withoutNotesTransport(previews, communities, {
      topic: TOPIC.toUpperCase().replace('0X', '0x'),
      community: NOTES.toUpperCase().replace('0X', '0x'),
    });
    expect(out.previews).toHaveLength(2);
  });

  it('without ids nothing is hidden', () => {
    const out = withoutNotesTransport(previews, communities, null);
    expect(out.previews).toBe(previews);
  });
});

describe('notesTransport', () => {
  beforeEach(() => {
    resetNotesTransport();
    vi.mocked(invoke).mockReset();
  });

  it('caches the ids once the community is known', async () => {
    vi.mocked(invoke).mockResolvedValue({ topic: TOPIC, community: NOTES });
    await notesTransport('k1');
    await notesTransport('k1');
    expect(invoke).toHaveBeenCalledTimes(1);
  });

  it('asks again while the community is unknown, and takes one a pull reported', async () => {
    vi.mocked(invoke).mockResolvedValue({ topic: TOPIC, community: null });
    await notesTransport('k1');
    rememberNotesCommunity('k1', NOTES);
    expect(await notesTransport('k1')).toEqual({ topic: TOPIC, community: NOTES });
    expect(invoke).toHaveBeenCalledTimes(1);
  });

  it('another profile does not get the previous one\'s ids', async () => {
    vi.mocked(invoke).mockResolvedValueOnce({ topic: TOPIC, community: NOTES });
    await notesTransport('k1');
    vi.mocked(invoke).mockResolvedValueOnce({ topic: '0xother', community: null });
    expect((await notesTransport('k2'))?.topic).toBe('0xother');
  });

  it('a failure yields null rather than an exception', async () => {
    vi.mocked(invoke).mockRejectedValue(new Error('backend not running'));
    expect(await notesTransport('k1')).toBeNull();
  });
});
