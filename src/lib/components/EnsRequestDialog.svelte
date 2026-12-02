<script lang="ts">
  /**
   * The confirmation Stauri shows when a dApp asks to register a name.
   *
   * Two domains share the dialog, because from the user's side it is one
   * decision: `name.eth` is bought from the ENS controller with ETH, and
   * `name.stateofus.eth` from the Status registrar with SNT. The plugin names
   * only the intent; the account, the price and the password are the
   * application's. The dialog reads the price itself, warns when the `.eth`
   * registrar refuses the controller (a contract-level refusal, not a wallet
   * problem), and hands the request to `ens_confirm_request`, which runs the
   * transactions in the background.
   */
  import { onMount, tick } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { i18n } from '$lib/i18n';
  import { formatUnits } from '$lib/utils/amount';
  import { formatError } from '$lib/utils/errors';
  import { walletState, loadWallet } from '$lib/stores/walletStore.svelte';

  interface EnsRequest {
    id: string;
    name: string;
    years: number;
    state: string;
    /** `eth` or `stateofus`. */
    domain: string;
    /** `ETH` or `SNT`. */
    currency: string;
    account: string;
    tx: string;
    error: string;
    ready_at: number;
    created_at: number;
  }

  /** The Status registrar's quote: price in SNT, fee in wei, ownership. */
  interface StateofusQuote {
    available: boolean;
    price: string;
    fee: string | null;
    owner: string;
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
  let statusQuote = $state<StateofusQuote | null>(null);
  let quoteError = $state('');
  let account = $state('');
  let password = $state('');
  let busy = $state(false);
  let error = $state('');
  /** The field the user is here for: the dialog exists to ask for the password. */
  let passwordInput = $state<HTMLInputElement | null>(null);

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
    statusQuote = null;
    quoteError = '';
    error = '';
    password = '';
    // The account list is filled by the wallet loader, which normally runs when
    // the Wallet section is opened. A dApp may ask first, and `.stateofus.eth`
    // is priced for the paying address — quoting before one is known sends an
    // empty address and comes back as "invalid wallet address".
    if (walletState.addresses.length === 0) {
      await loadWallet();
    }
    account = account || walletState.address || walletState.addresses[0] || '';
    // Focus before the price arrives, not after: the password is the one thing
    // this dialog needs from the user, and typing it should not wait for a
    // network round trip.
    await tick();
    passwordInput?.focus();
    if (account) await refreshQuote();
  }

  /**
   * Reads the price for the chosen domain.
   *
   * `.eth` needs no account; `.stateofus.eth` is priced by the wallet Router,
   * which quotes for the paying address — so that quote is read again whenever
   * the account changes.
   */
  async function refreshQuote(): Promise<void> {
    if (!request) return;
    // Nothing to quote yet: the first quote arrives once an account is chosen.
    if (request.domain === 'stateofus' && !account) return;
    // The previous answer belongs to the previous account: until the new one
    // arrives, the confirmation button must not look ready.
    quote = null;
    statusQuote = null;
    quoteError = '';
    try {
      if (request.domain === 'stateofus') {
        statusQuote = await invoke<StateofusQuote>('get_ens_quote', {
          chainId: 1,
          from: account,
          username: request.name,
        });
      } else {
        quote = await invoke<EthQuote>('get_ens_eth_quote', {
          name: request.name,
          years: request.years,
        });
      }
    } catch (e) {
      quoteError = formatError(e, i18n.t('Failed to check the name'));
    }
  }

  /** The button waits for the quote that belongs to this domain. */
  const ready = $derived(
    request !== null &&
      (request.domain === 'stateofus'
        ? !!statusQuote?.available
        : !!quote?.available && !!quote?.controller_ok),
  );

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

<svelte:window
  onkeydown={(e) => {
    if (e.key === 'Escape' && request) void cancel();
  }}
/>

{#if request}
  <div class="fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-4">
    <div class="w-full max-w-md rounded-xl border border-border bg-card p-5 shadow-lg">
      <div class="flex items-start justify-between gap-2">
        <h2 class="text-lg font-semibold text-foreground">
          {i18n.t('A dApp asks to register a name')}
        </h2>
        <button
          class="rounded-md border border-border px-2 py-1 text-sm text-muted-foreground hover:bg-secondary"
          onclick={cancel}
          aria-label={i18n.t('Cancel')}
          title={i18n.t('Cancel')}
        >
          ✕
        </button>
      </div>
      <p class="mt-1 text-sm text-muted-foreground">
        {#if request.domain === 'stateofus'}
          {request.name}.stateofus.eth · SNT
        {:else}
          {request.name}.eth · {request.years} {i18n.t('years')}
        {/if}
      </p>

      {#if quoteError}
        <p class="mt-3 text-sm text-destructive">{quoteError}</p>
      {:else if request.domain === 'stateofus'}
        {#if !statusQuote}
          <p class="mt-3 text-sm text-muted-foreground">{i18n.t('Checking the price…')}</p>
        {:else}
          <p class="mt-3 text-sm text-foreground">
            {i18n.t('Price')}: <span class="font-mono">{ether(statusQuote.price)} SNT</span>
          </p>
          {#if statusQuote.fee}
            <p class="mt-1 text-sm text-muted-foreground">
              {i18n.t('Network fee')}: <span class="font-mono">{ether(statusQuote.fee)} ETH</span>
            </p>
          {/if}
          {#if !statusQuote.available}
            <p class="mt-2 text-sm text-destructive">{i18n.t('This name is taken')}</p>
          {/if}
        {/if}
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
          onchange={() => void refreshQuote()}
        >
          {#each walletState.addresses as address (address)}
            <option value={address}>{address}</option>
          {/each}
        </select>
      </label>

      <label class="mt-3 block text-sm">
        <span class="text-muted-foreground">{i18n.t('Password')}</span>
        <input
          bind:this={passwordInput}
          type="password"
          class="mt-1 w-full rounded-md border border-border bg-background px-3 py-2"
          bind:value={password}
          onkeydown={(e) => {
            // A short entry is a slip, not a confirmation: Enter mid-typing must
            // not start a purchase. Six characters is shorter than any real
            // profile password, so this only filters obvious accidents.
            if (e.key === 'Enter' && password.length > 5 && ready && account && !busy) {
              e.preventDefault();
              void confirm();
            }
          }}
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
          disabled={busy || !ready || !account || !password}
        >
          {i18n.t('Confirm purchase')}
        </button>
      </div>
    </div>
  </div>
{/if}
