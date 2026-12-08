// @vitest-environment happy-dom
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/svelte';
import { tick } from 'svelte';
import DeleteProfileDialog from './DeleteProfileDialog.svelte';
import { walletState, loadWallet } from '$lib/stores/walletStore.svelte';
import { statusState } from '$lib/stores/statusStore.svelte';

vi.mock('$lib/stores/walletStore.svelte', async (importOriginal) => {
  const actual = await importOriginal<typeof import('$lib/stores/walletStore.svelte')>();
  return { ...actual, loadWallet: vi.fn() };
});

const ETH = {
  symbol: 'ETH',
  decimals: 18,
  balance: '400000000000000000',
  chainId: 1,
  tokenAddress: '0x0000000000000000000000000000000000000000',
  hasError: false,
};

async function settle() {
  for (let i = 0; i < 4; i++) {
    await Promise.resolve();
    await tick();
  }
}

function deleteButton() {
  return screen.getByRole('button', { name: 'Delete profile' }) as HTMLButtonElement;
}

describe('DeleteProfileDialog', () => {
  beforeEach(() => {
    vi.mocked(loadWallet).mockReset();
    walletState.loaded = true;
    walletState.isLoading = false;
    walletState.balances = [];
    statusState.isSeedSaved = true;
  });

  it('empty wallet: the phrase confirmation alone enables deletion', async () => {
    const onDelete = vi.fn().mockResolvedValue(undefined);
    render(DeleteProfileDialog, { onDelete, onClose: vi.fn(), onSavePhrase: vi.fn() });
    expect(screen.getByText('No funds found on the accounts of this profile.')).toBeInTheDocument();
    expect(deleteButton().disabled).toBe(true);

    await fireEvent.click(screen.getByLabelText('I have written down the seed phrase of this profile'));
    expect(deleteButton().disabled).toBe(false);
    await fireEvent.click(deleteButton());
    await settle();
    expect(onDelete).toHaveBeenCalledTimes(1);
  });

  it('funds are listed and need their own confirmation', async () => {
    walletState.balances = [ETH];
    render(DeleteProfileDialog, { onDelete: vi.fn(), onClose: vi.fn(), onSavePhrase: vi.fn() });
    expect(screen.getByText('This profile holds funds:')).toBeInTheDocument();
    expect(screen.getByText(/0\.4 ETH/)).toBeInTheDocument();

    await fireEvent.click(screen.getByLabelText('I have written down the seed phrase of this profile'));
    expect(deleteButton().disabled).toBe(true);
    await fireEvent.click(
      screen.getByLabelText('I understand that without the seed phrase the funds of this profile are lost')
    );
    expect(deleteButton().disabled).toBe(false);
  });

  it('NFTs are named as unchecked, not as absent', () => {
    render(DeleteProfileDialog, { onDelete: vi.fn(), onClose: vi.fn(), onSavePhrase: vi.fn() });
    expect(screen.getByText('Stauri cannot check NFTs. If the profile holds any, the same applies to them.')).toBeInTheDocument();
  });

  it('an unconfirmed phrase is called out, with a way to write it down', async () => {
    statusState.isSeedSaved = false;
    const onSavePhrase = vi.fn();
    render(DeleteProfileDialog, { onDelete: vi.fn(), onClose: vi.fn(), onSavePhrase });
    expect(screen.getByText('The seed phrase of this profile was never confirmed as written down.')).toBeInTheDocument();
    await fireEvent.click(screen.getByRole('button', { name: 'Write down the seed phrase' }));
    expect(onSavePhrase).toHaveBeenCalled();
  });

  it('a wallet not loaded yet is loaded, and deletion waits for it', async () => {
    walletState.loaded = false;
    walletState.isLoading = true;
    render(DeleteProfileDialog, { onDelete: vi.fn(), onClose: vi.fn(), onSavePhrase: vi.fn() });
    expect(loadWallet).toHaveBeenCalled();
    expect(screen.getByText('Checking balances...')).toBeInTheDocument();
    await fireEvent.click(screen.getByLabelText('I have written down the seed phrase of this profile'));
    expect(deleteButton().disabled).toBe(true);
  });

  it('a failed deletion shows the reason and can be retried', async () => {
    const onDelete = vi.fn().mockRejectedValue(new Error('disk is busy'));
    render(DeleteProfileDialog, { onDelete, onClose: vi.fn(), onSavePhrase: vi.fn() });
    await fireEvent.click(screen.getByLabelText('I have written down the seed phrase of this profile'));
    await fireEvent.click(deleteButton());
    await settle();
    expect(screen.getByText(/disk is busy/)).toBeInTheDocument();
    expect(deleteButton().disabled).toBe(false);
  });
});
