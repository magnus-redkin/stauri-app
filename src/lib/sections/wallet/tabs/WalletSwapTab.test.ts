// @vitest-environment happy-dom
import { describe, it, expect, vi } from 'vitest';
import { render, screen } from '@testing-library/svelte';
import WalletSwapTab from './WalletSwapTab.svelte';
import { swapState } from '$lib/stores/swapStore.svelte';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

describe('WalletSwapTab', () => {
  it('both sides are labelled "Select token": a swap pays from and to the same account', () => {
    swapState.step = 'form';
    render(WalletSwapTab);
    expect(document.querySelector('label[for="swap-from"]')?.textContent).toBe('Select token');
    expect(document.querySelector('label[for="swap-to"]')?.textContent).toBe('Select token');
    expect(screen.queryByText('From')).toBeNull();
  });
});
