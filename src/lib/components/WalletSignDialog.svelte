<script lang="ts">
  /**
   * Confirmation for a dApp that asks to sign or to send a transaction.
   *
   * The page cannot reach the key: `personal_sign` and `eth_sendTransaction`
   * wait in Rust while this dialog shows the origin, the exact bytes and — for a
   * transaction — the recipient, the amount and the fee. The password typed here
   * is the profile password; it goes to Rust once, is used for one signature and
   * is not kept anywhere.
   *
   * A wrong password keeps the request queued (Rust says so), so the dialog
   * stays open with the reason and the field cleared. Everything else that fails
   * closes it: the page has already been told.
   */
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { i18n } from '$lib/i18n';
  import { formatError } from '$lib/utils/errors';
  import { info, warn } from '$lib/utils/log';

  interface SignRequest {
    id: string;
    origin: string;
    kind: string;
    account: string;
    message: string;
    chain_id: number;
    to: string;
    value: string;
    data: string;
    fee: string;
    created_at: number;
    /** EIP-712 summary, present for `eth_signTypedData_v4`. */
    typed: TypedView | null;
  }

  interface TypedRow {
    label: string;
    value: string;
    depth: number;
  }

  interface TypedView {
    primary_type: string;
    domain: TypedRow[];
    fields: TypedRow[];
    chain_mismatch: boolean;
  }

  let request = $state<SignRequest | null>(null);
  let password = $state('');
  let busy = $state(false);
  let error = $state('');

  onMount(() => {
    void poll();
    const timer = setInterval(poll, 1000);
    return () => clearInterval(timer);
  });

  async function poll(): Promise<void> {
    if (request || busy) return;
    try {
      const list = await invoke<SignRequest[]>('wallet_sign_pending');
      if (list.length > 0) {
        info('[wallet] signing request:', list[0].kind, list[0].origin);
        password = '';
        error = '';
        request = list[0];
      }
    } catch (e) {
      warn('[wallet] signing poll failed:', e);
    }
  }

  function host(): string {
    try {
      return new URL(request?.origin ?? '').host || request?.origin || '';
    } catch {
      return request?.origin ?? '';
    }
  }

  /** Wei as ETH with six decimals; the full value stays in the title. */
  function eth(wei: string): string {
    if (!wei) return '';
    try {
      const value = BigInt(wei);
      const whole = value / 10n ** 18n;
      const fraction = (value % 10n ** 18n).toString().padStart(18, '0').slice(0, 6);
      return `${whole}.${fraction}`;
    } catch {
      return wei;
    }
  }

  /** Calldata shortened for the screen: selector and the first bytes. */
  function dataPreview(data: string): string {
    return data.length > 74 ? `${data.slice(0, 74)}… (${(data.length - 2) / 2} bytes)` : data;
  }

  async function decline(): Promise<void> {
    if (!request) return;
    busy = true;
    try {
      await invoke('wallet_sign_answer', { id: request.id, password: null });
      request = null;
    } catch (e) {
      error = formatError(e);
    } finally {
      busy = false;
    }
  }

  async function answer(): Promise<void> {
    if (!request || !password) return;
    busy = true;
    error = '';
    try {
      await invoke('wallet_sign_answer', { id: request.id, password });
      request = null;
      password = '';
    } catch (e) {
      // The request survives only a wrong password; then the field is cleared
      // and the reason is shown. Otherwise Rust already told the page, and the
      // dialog closes with the reason left on screen.
      error = formatError(e);
      password = '';
      const stillOpen = (await invoke<SignRequest[]>('wallet_sign_pending')).some(
        (r) => r.id === request?.id,
      );
      if (!stillOpen) request = null;
    } finally {
      busy = false;
    }
  }
</script>

{#if request}
  <div class="fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-4">
    <div class="w-full max-w-md rounded-xl border border-border bg-card p-5 shadow-lg">
      <h2 class="text-lg font-semibold text-foreground">
        {request.kind === 'eth_sendTransaction'
          ? i18n.t('A dApp asks you to send a transaction')
          : request.kind === 'eth_signTypedData_v4'
            ? i18n.t('A dApp asks you to sign typed data')
            : i18n.t('A dApp asks you to sign a message')}
      </h2>
      <p class="mt-1 text-sm text-muted-foreground break-words">{host()}</p>
      <p class="mt-1 font-mono text-xs text-muted-foreground">{request.account}</p>

      {#if request.kind === 'eth_signTypedData_v4' && request.typed}
        <dl class="mt-4 space-y-1 text-sm">
          <dt class="text-muted-foreground">{i18n.t('Domain')}</dt>
          {#each request.typed.domain as row (row.label)}
            <div class="flex gap-2">
              <dt class="w-24 shrink-0 text-xs text-muted-foreground">{row.label}</dt>
              <dd class="break-all font-mono text-xs">{row.value}</dd>
            </div>
          {/each}
          <dt class="pt-2 text-muted-foreground">{request.typed.primary_type}</dt>
          {#each request.typed.fields as row (`${row.label}-${row.depth}`)}
            <div class="flex gap-2" style="padding-left: {row.depth * 12}px">
              <dt class="w-24 shrink-0 text-xs text-muted-foreground">{row.label}</dt>
              <dd class="break-all font-mono text-xs">{row.value}</dd>
            </div>
          {/each}
        </dl>

        {#if request.typed.chain_mismatch}
          <p class="mt-3 rounded-md border border-warning/40 bg-warning/10 p-2 text-xs text-warning">
            {i18n.t('This structure names a network other than the active one')}
          </p>
        {/if}
      {:else if request.kind === 'personal_sign'}
        <p class="mt-4 text-sm text-muted-foreground">{i18n.t('Message')}</p>
        <pre
          class="mt-1 max-h-40 overflow-auto whitespace-pre-wrap break-words rounded-md border border-border bg-background p-3 font-mono text-xs"
        >{request.message}</pre>
      {:else}
        <dl class="mt-4 space-y-2 text-sm">
          <div>
            <dt class="text-muted-foreground">{i18n.t('Recipient')}</dt>
            <dd class="break-all font-mono text-xs">{request.to}</dd>
          </div>
          <div>
            <dt class="text-muted-foreground">{i18n.t('Amount')}</dt>
            <dd title="{request.value} wei">
              {eth(request.value)} ETH
              <span class="text-xs text-muted-foreground">({request.value} wei)</span>
            </dd>
          </div>
          <div>
            <dt class="text-muted-foreground">{i18n.t('Network fee')}</dt>
            <dd title="{request.fee} wei">
              {eth(request.fee)} ETH
              <span class="text-xs text-muted-foreground">({request.fee} wei)</span>
            </dd>
          </div>
          {#if request.data}
            <div>
              <dt class="text-muted-foreground">{i18n.t('Data')}</dt>
              <dd class="break-all font-mono text-xs">{dataPreview(request.data)}</dd>
            </div>
          {/if}
        </dl>
      {/if}

      <label class="mt-4 block text-sm">
        <span class="text-muted-foreground">{i18n.t('Password')}</span>
        <input
          type="password"
          autocomplete="off"
          class="mt-1 w-full rounded-md border border-border bg-background px-3 py-2"
          bind:value={password}
          onkeydown={(e) => e.key === 'Enter' && answer()}
        />
      </label>

      {#if error}
        <p class="mt-3 text-sm text-destructive">{error}</p>
      {/if}

      <div class="mt-5 flex items-center justify-end gap-2">
        <button
          class="rounded-md border border-border px-3 py-2 text-sm"
          onclick={decline}
          disabled={busy}
        >
          {i18n.t('Decline')}
        </button>
        <button
          class="rounded-md bg-primary px-3 py-2 text-sm text-primary-foreground disabled:opacity-60"
          onclick={answer}
          disabled={busy || !password}
        >
          {request.kind === 'eth_sendTransaction' ? i18n.t('Send') : i18n.t('Sign')}
        </button>
      </div>
    </div>
  </div>
{/if}
