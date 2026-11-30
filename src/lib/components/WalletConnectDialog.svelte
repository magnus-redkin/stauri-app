<script lang="ts">
  /**
   * Consent for a dApp that asks to connect to the wallet.
   *
   * The page cannot grant anything itself: `eth_requestAccounts` waits in Rust
   * while this dialog asks. The answer goes back through `wallet_answer`, which
   * only the application window may call.
   *
   * Every connection request is shown, even for an origin approved before: the
   * account already granted comes preselected (`current`), and the user can pick
   * another one. The silent call is `eth_accounts`, which the wallet answers
   * without asking.
   */
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { i18n } from '$lib/i18n';
  import { formatError } from '$lib/utils/errors';
  import { info, warn } from '$lib/utils/log';
  import { walletState, loadWallet } from '$lib/stores/walletStore.svelte';

  interface PendingRequest {
    id: string;
    origin: string;
    method: string;
    /** Account this origin already has, if any. */
    current: string | null;
    created_at: number;
  }

  let request = $state<PendingRequest | null>(null);
  let account = $state('');
  let busy = $state(false);
  let error = $state('');

  onMount(() => {
    // The account list is filled by the wallet loader, which normally runs when the
    // Wallet section is opened. A dApp may ask first, so the dialog loads it itself.
    if (walletState.addresses.length === 0) {
      void loadWallet();
    }
    void poll();
    const timer = setInterval(poll, 1000);
    return () => clearInterval(timer);
  });

  async function poll(): Promise<void> {
    if (request || busy) return;
    try {
      const list = await invoke<PendingRequest[]>('wallet_pending');
      if (list.length > 0) {
        info('[wallet] pending requests:', list.length, list[0]?.origin);
        // The account list has to be there before the dialog mounts: a `<select>`
        // whose options appear after it is bound drops the value, and the user is
        // left with an empty field they must fill by hand.
        if (walletState.addresses.length === 0) {
          await loadWallet();
        }
        // The account this origin already has comes first: the request is shown
        // again so the user can keep it or pick another one.
        const preferred = list[0].current || walletState.address || walletState.addresses[0];
        account = preferred && walletState.addresses.includes(preferred)
          ? preferred
          : walletState.addresses[0] || '';
        error = '';
        request = list[0];
      }
    } catch (e) {
      // Logged, not silent: a wrong command name here once meant the dialog never
      // appeared and the page waited until the request expired.
      warn('[wallet] pending poll failed:', e);
    }
  }

  function host(): string {
    try {
      return new URL(request?.origin ?? '').host || request?.origin || '';
    } catch {
      return request?.origin ?? '';
    }
  }

  async function answer(address: string | null): Promise<void> {
    if (!request) return;
    busy = true;
    error = '';
    try {
      await invoke('wallet_answer', { id: request.id, address });
      request = null;
    } catch (e) {
      error = formatError(e);
    } finally {
      busy = false;
    }
  }
</script>

{#if request}
  <div class="fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-4">
    <div class="w-full max-w-md rounded-xl border border-border bg-card p-5 shadow-lg">
      <h2 class="text-lg font-semibold text-foreground">
        {i18n.t('A dApp asks to connect to your wallet')}
      </h2>
      <p class="mt-1 text-sm text-muted-foreground break-words">{host()}</p>
      <p class="mt-1 font-mono text-xs text-muted-foreground">{request.method}</p>

      <label class="mt-4 block text-sm">
        <span class="text-muted-foreground">{i18n.t('Account')}</span>
        <select
          class="mt-1 w-full rounded-md border border-border bg-background px-3 py-2"
          bind:value={account}
        >
          {#each walletState.addresses as address (address)}
            <option value={address}>{address}</option>
          {/each}
        </select>
      </label>

      {#if request.current && request.current === account}
        <p class="mt-2 text-xs text-muted-foreground">
          {i18n.t('This account is already connected')}
        </p>
      {/if}

      {#if error}
        <p class="mt-3 text-sm text-destructive">{error}</p>
      {/if}

      <div class="mt-5 flex items-center justify-end gap-2">
        <button
          class="rounded-md border border-border px-3 py-2 text-sm"
          onclick={() => answer(null)}
          disabled={busy}
        >
          {i18n.t('Decline')}
        </button>
        <button
          class="rounded-md bg-primary px-3 py-2 text-sm text-primary-foreground disabled:opacity-60"
          onclick={() => answer(account)}
          disabled={busy || !account}
        >
          {i18n.t('Allow')}
        </button>
      </div>
    </div>
  </div>
{/if}
