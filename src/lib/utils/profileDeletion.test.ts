// @vitest-environment happy-dom
import { describe, it, expect } from 'vitest';
import { assetsAtRisk, canConfirmDeletion, forgetProfileTraces } from './profileDeletion';
import { rememberProfileName, profileName } from '$lib/stores/profileNames';
import { seedSavedKey } from '$lib/stores/statusStore.svelte';

const token = (over: Partial<any>) => ({
  symbol: 'ETH',
  decimals: 18,
  balance: '0',
  chainId: 1,
  tokenAddress: '0x0000000000000000000000000000000000000000',
  hasError: false,
  ...over,
});

describe('assetsAtRisk', () => {
  it('lists non-zero balances with their chain', () => {
    const { assets, unchecked } = assetsAtRisk([
      token({ balance: '400000000000000000' }),
      token({ symbol: 'USDC', decimals: 6, balance: '0', chainId: 10 }),
      token({ symbol: 'SNT', balance: '5000000000000000000', chainId: 10 }),
    ]);
    expect(unchecked).toBe(0);
    expect(assets.map((a) => a.symbol)).toEqual(['ETH', 'SNT']);
    expect(assets[0]).toEqual({ symbol: 'ETH', amount: expect.stringContaining('0.4'), chain: 'Ethereum' });
    expect(assets[1].chain).toBe('Optimism');
  });

  it('counts tokens whose network did not answer instead of treating them as empty', () => {
    const { assets, unchecked } = assetsAtRisk([token({ hasError: true, balance: '0' })]);
    expect(assets).toEqual([]);
    expect(unchecked).toBe(1);
  });

  it('an empty wallet puts nothing at stake', () => {
    expect(assetsAtRisk([token({}), token({ balance: '000' })])).toEqual({ assets: [], unchecked: 0 });
  });
});

describe('canConfirmDeletion', () => {
  const base = { phraseConfirmed: true, fundsConfirmed: false, hasAssets: false, unchecked: 0 };

  it('needs the phrase confirmation always', () => {
    expect(canConfirmDeletion({ ...base, phraseConfirmed: false })).toBe(false);
    expect(canConfirmDeletion(base)).toBe(true);
  });

  it('needs the funds confirmation when there are funds', () => {
    expect(canConfirmDeletion({ ...base, hasAssets: true })).toBe(false);
    expect(canConfirmDeletion({ ...base, hasAssets: true, fundsConfirmed: true })).toBe(true);
  });

  it('needs it too when some networks could not be checked', () => {
    expect(canConfirmDeletion({ ...base, unchecked: 2 })).toBe(false);
    expect(canConfirmDeletion({ ...base, unchecked: 2, fundsConfirmed: true })).toBe(true);
  });
});

describe('forgetProfileTraces', () => {
  it('drops the cached name and the phrase flag of that profile only', () => {
    rememberProfileName('k1', 'Alice');
    rememberProfileName('k2', 'Bob');
    localStorage.setItem(seedSavedKey('k1'), 'true');
    localStorage.setItem(seedSavedKey('k2'), 'true');

    forgetProfileTraces('k1');

    expect(profileName('k1')).toBeUndefined();
    expect(localStorage.getItem(seedSavedKey('k1'))).toBeNull();
    expect(profileName('k2')).toBe('Bob');
    expect(localStorage.getItem(seedSavedKey('k2'))).toBe('true');
  });
});
