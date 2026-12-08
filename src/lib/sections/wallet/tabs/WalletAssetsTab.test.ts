// @vitest-environment happy-dom
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { render, screen } from '@testing-library/svelte';
import { tick } from 'svelte';
import WalletAssetsTab from './WalletAssetsTab.svelte';
import { walletState } from '$lib/stores/walletStore.svelte';

const ETH = {
  symbol: 'ETH',
  decimals: 18,
  balance: '1500000000000000000',
  chainId: 1,
  tokenAddress: '0x0000000000000000000000000000000000000000',
  hasError: false,
};

describe('WalletAssetsTab: a background refresh keeps the list on screen', () => {
  beforeEach(() => {
    // Icons for unknown tokens are fetched from a CDN; the test needs no network.
    vi.stubGlobal('fetch', vi.fn().mockRejectedValue(new Error('offline')));
    walletState.balances = [ETH];
    walletState.prices = {};
    walletState.error = '';
    walletState.rpcError = '';
  });

  afterEach(() => {
    vi.unstubAllGlobals();
    walletState.isLoading = false;
    walletState.loaded = false;
    walletState.balances = [];
  });

  it('shows the loader on the first load, before any balances', () => {
    walletState.loaded = false;
    walletState.isLoading = true;
    render(WalletAssetsTab);
    expect(screen.getByText('Loading balances...')).toBeInTheDocument();
  });

  it('keeps the rows while the poll is refreshing', async () => {
    walletState.loaded = true;
    walletState.isLoading = false;
    render(WalletAssetsTab);
    const row = screen.getByText('ETH');

    // What every 3 s poll does: a request is in flight, balances are already loaded.
    walletState.isLoading = true;
    await tick();

    expect(screen.queryByText('Loading balances...')).toBeNull();
    // The same node: the list was not unmounted and rebuilt, so the scroll stays.
    expect(screen.getByText('ETH')).toBe(row);

    walletState.isLoading = false;
    await tick();
    expect(screen.getByText('ETH')).toBe(row);
  });
});
