// @vitest-environment happy-dom
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/svelte';
import { tick } from 'svelte';
import WalletSendTab from './WalletSendTab.svelte';
import { walletState } from '$lib/stores/walletStore.svelte';
import { chatsState } from '$lib/stores/chatsStore.svelte';
import { statusState } from '$lib/stores/statusStore.svelte';
import { contactSharedAccounts, ensAddressOf, ensGetName } from '$lib/status/wallet';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

vi.mock('$lib/status/wallet', async (importOriginal) => {
  const actual = await importOriginal<typeof import('$lib/status/wallet')>();
  return {
    ...actual,
    contactSharedAccounts: vi.fn(),
    ensAddressOf: vi.fn(),
    ensGetName: vi.fn(),
  };
});

const MAIN = '0x1111111111111111111111111111111111111111';
const SAVINGS = '0x2222222222222222222222222222222222222222';
const BOB_ACC = '0xbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb';

async function settle() {
  for (let i = 0; i < 5; i++) {
    await Promise.resolve();
    await tick();
  }
}

describe('WalletSendTab: choosing a recipient', () => {
  beforeEach(() => {
    vi.mocked(contactSharedAccounts).mockReset();
    vi.mocked(ensAddressOf).mockReset().mockResolvedValue('');
    vi.mocked(ensGetName).mockReset().mockResolvedValue('');
    statusState.backendRunning = true;
    walletState.address = MAIN;
    walletState.accounts = [
      { address: MAIN, name: 'Main' },
      { address: SAVINGS, name: 'Savings' },
    ];
    walletState.balances = [];
    chatsState.contacts = [
      { id: '0xbob', displayName: 'Bob', mutual: true },
      { id: '0xdave', displayName: 'Dave', mutual: true },
    ];
    vi.mocked(contactSharedAccounts).mockImplementation(async (id: string) =>
      id === '0xbob' ? [{ address: BOB_ACC, name: 'Bob main' }] : []
    );
  });

  afterEach(() => {
    chatsState.contacts = [];
    walletState.accounts = [];
  });

  it('"⋯" lists own accounts (without the sending one) and contacts with a known address', async () => {
    render(WalletSendTab);
    await fireEvent.click(screen.getByRole('button', { name: 'Choose a recipient' }));
    await settle();

    const dialog = screen.getByRole('dialog');
    expect(dialog.textContent).toContain('Savings');
    expect(dialog.textContent).not.toContain('Main');
    expect(dialog.textContent).toContain('Bob');
    // Dave shared nothing: listed, but not pickable, with the reason.
    expect(dialog.textContent).toContain('Has not shared a wallet address');
    const dave = screen.getByText('Dave').closest('button') as HTMLButtonElement;
    expect(dave.disabled).toBe(true);
  });

  it('picking a contact fills the field with their shared address', async () => {
    render(WalletSendTab);
    await fireEvent.click(screen.getByRole('button', { name: 'Choose a recipient' }));
    await settle();
    await fireEvent.click(screen.getByText('Bob').closest('button')!);
    await settle();

    expect((document.getElementById('send-to') as HTMLInputElement).value).toBe(BOB_ACC);
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('right click in the field opens the menu, the list is one item away', async () => {
    render(WalletSendTab);
    await fireEvent.contextMenu(document.getElementById('send-to')!);
    await settle();
    // The menu offers the list and paste; the dialog itself is not opened yet.
    expect(screen.getByRole('menu')).toBeInTheDocument();
    expect(screen.queryByRole('dialog')).toBeNull();

    await fireEvent.click(screen.getByRole('menuitem', { name: 'Choose from list' }));
    await settle();
    expect(screen.getByRole('dialog')).toBeInTheDocument();
  });

  it('Shift + right click keeps the native menu', async () => {
    render(WalletSendTab);
    await fireEvent.contextMenu(document.getElementById('send-to')!, { shiftKey: true });
    await settle();
    expect(screen.queryByRole('menu')).toBeNull();
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('shared accounts are fetched once, not on every opening', async () => {
    render(WalletSendTab);
    const open = screen.getByRole('button', { name: 'Choose a recipient' });
    await fireEvent.click(open);
    await settle();
    await fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    await fireEvent.click(open);
    await settle();
    expect(contactSharedAccounts).toHaveBeenCalledTimes(2); // Bob and Dave, once each
  });
});
