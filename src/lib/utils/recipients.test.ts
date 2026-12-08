import { describe, it, expect } from 'vitest';
import { recipientCandidates, shortAddress } from './recipients';

const A1 = '0x1111111111111111111111111111111111111111';
const A2 = '0x2222222222222222222222222222222222222222';
const BOB_ACC = '0xbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb';

const own = [
  { address: A1, name: 'Main' },
  { address: A2, name: 'Savings' },
];

const contacts = [
  { id: '0xbob', displayName: 'Bob', mutual: true },
  { id: '0xcarol', displayName: 'Carol', mutual: true, ensVerified: true, name: 'carol.eth' },
  { id: '0xdave', displayName: 'Dave', mutual: true },
  { id: '0xeve', displayName: 'Eve', mutual: false },
  { id: '0xmallory', displayName: 'Mallory', mutual: true, blocked: true },
];

describe('recipientCandidates', () => {
  it('own accounts first, without the one sending', () => {
    const list = recipientCandidates(own, A1, [], new Map());
    expect(list.map((c) => c.value)).toEqual([A2]);
    expect(list[0].kind).toBe('own');
  });

  it('a contact who shared an account is offered by that address', () => {
    const shared = new Map([['0xbob', [{ address: BOB_ACC, name: 'Bob main' }]]]);
    const bob = recipientCandidates(own, A1, contacts, shared).filter((c) => c.title === 'Bob');
    expect(bob).toHaveLength(1);
    expect(bob[0].value).toBe(BOB_ACC);
    expect(bob[0].subtitle).toContain('Bob main');
  });

  it('a verified ENS name is offered as the name, resolved by the field', () => {
    const carol = recipientCandidates(own, A1, contacts, new Map([['0xcarol', []]])).filter(
      (c) => c.title === 'Carol'
    );
    expect(carol.map((c) => c.value)).toEqual(['carol.eth']);
  });

  it('a contact with no known address is listed, disabled, once loaded', () => {
    const shared = new Map([['0xdave', []]]);
    const dave = recipientCandidates(own, A1, contacts, shared).filter((c) => c.title === 'Dave');
    expect(dave).toEqual([expect.objectContaining({ value: '', reason: 'no-address' })]);
  });

  it('nothing is claimed for a contact whose profile is not loaded yet', () => {
    const dave = recipientCandidates(own, A1, contacts, new Map()).filter((c) => c.title === 'Dave');
    expect(dave).toEqual([]);
  });

  it('non-mutual and blocked contacts are not offered', () => {
    const titles = recipientCandidates(own, A1, contacts, new Map([['0xeve', []], ['0xmallory', []]])).map(
      (c) => c.title
    );
    expect(titles).not.toContain('Eve');
    expect(titles).not.toContain('Mallory');
  });

  it('the same shared address twice is offered once', () => {
    const shared = new Map([['0xbob', [{ address: BOB_ACC }, { address: BOB_ACC.toUpperCase().replace('0X', '0x') }]]]);
    const bob = recipientCandidates([], '', contacts, shared).filter((c) => c.title === 'Bob');
    expect(bob).toHaveLength(1);
  });
});

describe('shortAddress', () => {
  it('keeps the ends', () => {
    expect(shortAddress(A1)).toBe('0x111111…111111');
  });
});
