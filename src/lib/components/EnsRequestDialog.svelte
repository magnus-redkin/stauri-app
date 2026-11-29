<script lang="ts">
  /**
   * The confirmation Stauri shows when a dApp asks to register an `.eth` name.
   *
   * The plugin names only the intent; the account, the price and the password
   * are the application's. The dialog reads the price itself, warns when the
   * registrar refuses the controller (a contract-level refusal, not a wallet
   * problem), and hands the request to `ens_confirm_request`, which runs both
   * transactions in the background.
   */
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { i18n } from '$lib/i18n';
  import { formatUnits } from '$lib/utils/amount';
  import { formatError } from '$lib/utils/errors';
  import { walletState } from '$lib/stores/walletStore.svelte';

  interface EnsRequest {
    id: string;
    name: string;
    years: number;
    state: string;
    account: string;
    tx: string;
    error: string;
    ready_at: number;
    created_at: number;
  }

  interface EthQuote {
    available: boolean;
    rent: string;
    premium: string;
    controller_ok: boolean;
    min_age: number;
    owner: string;
    resolver: string;
  }

  let request = $state<EnsRequest | null>(null);
  let quote = $state<EthQuote | null>(null);
  let quoteError = $state('');
  let account = $state('');
  let password = $state('');
  let busy = $state(false);
  let error = $state('');

  onMount(() => {
    void poll();
    const timer = setInterval(poll, 2000);
    return () => clearInterval(timer);
  });

  async function poll(): Promise<void> {
    if (request || busy) return;
    try {
      const list = await invoke<EnsRequest[]>('ens_requests');
      if (list.length > 0) await show(list[0]);
    } catch {
      // The backend is not up yet; the next tick tries again.
    }
  }

  async function show(next: EnsRequest): Promise<void> {
    request = next;
    quote = null;
    quoteError = '';
    error = '';
    password = '';
    account = account || walletState.address || walletState.addresses[0] || '';
    try {
      quote = await invoke<EthQuote>('get_ens_eth_quote', {
        name: next.name,
        years: next.years,
      });
    } catch (e) {
      quoteError = formatError(e, i18n.t('Failed to check the name'));
    }
  }

  async function confirm(): Promise<void> {
    if (!request) return;
    busy = true;
    error = '';
    try {
      await invoke('ens_confirm_request', { id: request.id, account, password });
      request = null;
      password = '';
    } catch (e) {
      error = formatError(e);
    } finally {
      busy = false;
    }
  }

  async function cancel(): Promise<void> {
    if (!request) return;
    try {
      await invoke('ens_cancel_request', { id: request.id });
    } catch {
      // Already running: the purchase cannot be cancelled here.
    }
    request = null;
    password = '';
  }

  function ether(wei: string): string {
    try {
      return formatUnits(BigInt(wei), 18);
    } catch {
      return '—';
    }
  }
</script>

{#if request}
  <div class="fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-4">
    <div class="w-full max-w-md rounded-xl border border-border bg-card p-5 shadow-lg">
      <h2 class="text-lg font-semibold text-foreground">
        {i18n.t('A dApp asks to register a name')}
      </h2>
      <p class="mt-1 text-sm text-muted-foreground">
        {request.name}.eth · {request.years} {i18n.t('years')}
      </p>

      {#if quoteError}
        <p class="mt-3 text-sm text-destructive">{quoteError}</p>
      {:else if !quote}
        <p class="mt-3 text-sm text-muted-foreground">{i18n.t('Checking the price…')}</p>
      {:else}
        <p class="mt-3 text-sm text-foreground">
          {i18n.t('Price')}: <span class="font-mono">{ether(quote.rent)} ETH</span>
        </p>
        {#if !quote.available}
          <p class="mt-2 text-sm text-destructive">{i18n.t('This name is taken')}</p>
        {/if}
        {#if !quote.controller_ok}
          <p class="mt-2 text-sm text-warning">
            {i18n.t('The registrar does not authorize the controller: register() is rejected by the contract.')}
          </p>
        {/if}
      {/if}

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

      <label class="mt-3 block text-sm">
        <span class="text-muted-foreground">{i18n.t('Password')}</span>
        <input
          type="password"
          class="mt-1 w-full rounded-md border border-border bg-background px-3 py-2"
          bind:value={password}
          autocomplete="current-password"
        />
      </label>

      {#if error}
        <p class="mt-3 text-sm text-destructive">{error}</p>
      {/if}

      <div class="mt-5 flex items-center justify-end gap-2">
        <button class="rounded-md border border-border px-3 py-2 text-sm" onclick={cancel}>
          {i18n.t('Cancel')}
        </button>
        <button
          class="rounded-md bg-primary px-3 py-2 text-sm text-primary-foreground disabled:opacity-60"
          onclick={confirm}
          disabled={busy || !quote?.available || !quote?.controller_ok || !account || !password}
        >
          {i18n.t('Confirm purchase')}
        </button>
      </div>
    </div>
  </div>
{/if}
