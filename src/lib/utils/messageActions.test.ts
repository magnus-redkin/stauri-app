import { describe, it, expect } from 'vitest';
import {
  canEditMessage,
  deleteMode,
  forwardTargets,
  forwardText,
  isShown,
  messagesFingerprint,
  PENDING_ID_PREFIX,
} from './messageActions';

// Uncompressed keys differ only in the prefix byte rules samePublicKey handles;
// two distinct keys are enough here.
const ME = '0x04' + 'a'.repeat(128);
const OTHER = '0x04' + 'b'.repeat(128);

describe('canEditMessage', () => {
  it('own text message: yes', () => {
    expect(canEditMessage({ id: '0x1', from: ME, contentType: 1 }, ME)).toBe(true);
  });
  it("someone else's message: no", () => {
    expect(canEditMessage({ id: '0x1', from: OTHER, contentType: 1 }, ME)).toBe(false);
  });
  it('a sticker or audio cannot be edited (status-go refuses)', () => {
    expect(canEditMessage({ id: '0x1', from: ME, contentType: 2 }, ME)).toBe(false);
    expect(canEditMessage({ id: '0x1', from: ME, contentType: 8 }, ME)).toBe(false);
  });
  it('an optimistic copy without a real id cannot be edited yet', () => {
    expect(canEditMessage({ id: `${PENDING_ID_PREFIX}1`, from: ME, contentType: 1 }, ME)).toBe(false);
    expect(canEditMessage({ from: ME, contentType: 1 }, ME)).toBe(false);
  });
});

describe('deleteMode', () => {
  it('own message: for everyone', () => {
    expect(deleteMode({ id: '0x1', from: ME, contentType: 1 }, ME, false)).toBe('everyone');
  });
  it("someone else's message: only for me", () => {
    expect(deleteMode({ id: '0x1', from: OTHER, contentType: 1 }, ME, false)).toBe('me');
  });
  it("a moderator deletes someone else's message for everyone", () => {
    expect(deleteMode({ id: '0x1', from: OTHER, contentType: 1 }, ME, true)).toBe('everyone');
  });
  it('a contact request card is not deletable for everyone, only hidden', () => {
    expect(deleteMode({ id: '0x1', from: ME, contentType: 11 }, ME, false)).toBe('me');
  });
  it('an unsaved copy cannot be deleted', () => {
    expect(deleteMode({ id: `${PENDING_ID_PREFIX}1`, from: ME }, ME, false)).toBeNull();
  });
});

describe('isShown', () => {
  it('hides deleted and deleted-for-me records the node still returns', () => {
    expect(isShown({ id: '1' })).toBe(true);
    expect(isShown({ id: '1', deleted: true })).toBe(false);
    expect(isShown({ id: '1', deletedForMe: true })).toBe(false);
  });
});

describe('forwardTargets', () => {
  const items: any[] = [
    { id: 'here', name: 'Current', type: 'direct' },
    { id: 'dm', name: 'Bob', type: 'direct' },
    { id: 'pending', name: 'Pending', type: 'direct', isPendingRequest: true },
    { id: 'sent', name: 'Sent', type: 'direct', isRequestSent: true },
    { id: 'feed:x', name: 'Feed', type: 'external' },
    { id: 'ro', name: 'Read-only', type: 'community', communityId: 'c1', canPost: false },
    { id: 'news-own', name: 'My news', type: 'community', communityId: 'c-own', kind: 'news' },
    { id: 'news-foreign', name: 'Their news', type: 'community', communityId: 'c-member', kind: 'news' },
    { id: 'issues', name: 'Issues', type: 'community', communityId: 'c-member', kind: 'issues' },
  ];
  const communities = [
    { id: 'c-own', memberRole: 1 }, // ROLE_OWNER
    { id: 'c-member', memberRole: 0 },
  ];

  it('offers only chats where a new message can be written', () => {
    const ids = forwardTargets(items, communities, 'here').map((c) => c.id);
    expect(ids).toEqual(['dm', 'news-own', 'issues']);
  });
});

describe('forwardText', () => {
  it('names the source chat above the text', () => {
    expect(forwardText('hi', { chat: 'News' })).toBe('↪ Forwarded from News\nhi');
  });
  it("someone else's message also names its author", () => {
    expect(forwardText('hi', { chat: 'News', author: 'Alice' })).toBe(
      '↪ Forwarded from News · Alice\nhi'
    );
  });
  it('keeps the text intact, line breaks included', () => {
    expect(forwardText('a\nb', { chat: 'Bob' })).toBe('↪ Forwarded from Bob\na\nb');
  });
  it('a chat without a name still gets a header', () => {
    expect(forwardText('hi', { chat: '  ' })).toBe('↪ Forwarded from …\nhi');
  });
});

describe('messagesFingerprint', () => {
  it('changes on an edit or a deletion in the middle, not only at the end', () => {
    const base = [{ id: 'a' }, { id: 'b' }, { id: 'c' }];
    const fp = messagesFingerprint(base);
    expect(messagesFingerprint([{ id: 'a' }, { id: 'b', editedAt: 5 }, { id: 'c' }])).not.toBe(fp);
    expect(messagesFingerprint([{ id: 'a' }, { id: 'b', deleted: true }, { id: 'c' }])).not.toBe(fp);
    expect(messagesFingerprint([{ id: 'a' }, { id: 'b' }, { id: 'c' }])).toBe(fp);
  });
});
