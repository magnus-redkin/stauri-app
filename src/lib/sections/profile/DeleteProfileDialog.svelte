<!--
  Confirmation of "Delete profile from this device".

  What it says, in order of importance:
  1. only the seed phrase brings the profile and the wallet back — with a way to
     save the phrase right here when it was never confirmed;
  2. the funds the profile holds, listed, because "0.4 ETH" makes the risk concrete;
     networks that did not answer are reported, not counted as empty;
  3. NFTs cannot be checked, said plainly.

  The delete button needs the phrase confirmation, and the funds confirmation when
  there are funds or unchecked networks (`canConfirmDeletion`).
-->
<script lang="ts">
  import { i18n } from '$lib/i18n';
  import { statusState } from '$lib/stores/statusStore.svelte';
  import { walletState, loadWallet } from '$lib/stores/walletStore.svelte';
  import { assetsAtRisk, canConfirmDeletion } from '$lib/utils/profileDeletion';
  import { formatError } from '$lib/utils/errors';

  let {
    onDelete,
    onClose,
    onSavePhrase,
  }: {
    /** Performs the deletion; the app leaves the profile when it resolves. */
    onDelete: () => Promise<void>;
    onClose: () => void;
    /** Opens the seed phrase screen; offered while the phrase is not confirmed. */
    onSavePhrase: () => void;
  } = $props();

  let phraseConfirmed = $state(false);
  let fundsConfirmed = $state(false);
  let deleting = $state(false);
  let failure = $state('');

  // Balances may not be loaded when the wallet was never opened in this session.
  $effect(() => {
    if (!walletState.loaded) void loadWallet();
  });

  const checking = $derived(!walletState.loaded && walletState.isLoading);
  const risk = $derived(assetsAtRisk(walletState.balances));
  const canDelete = $derived(
    !deleting &&
      !checking &&
      canConfirmDeletion({
        phraseConfirmed,
        fundsConfirmed,
        hasAssets: risk.assets.length > 0,
        unchecked: risk.unchecked,
      })
  );

  async function confirm() {
    if (!canDelete) return;
    deleting = true;
    failure = '';
    try {
      await onDelete();
    } catch (e) {
      failure = formatError(e);
      deleting = false;
    }
  }

  $effect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && !deleting) onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  });
</script>

<div class="fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-4">
  <div
    role="dialog"
    aria-modal="true"
    aria-labelledby="delete-profile-title"
    class="flex max-h-[90vh] w-full max-w-md flex-col gap-3 overflow-y-auto rounded-xl border border-border bg-card p-5 shadow-lg"
  >
    <h2 id="delete-profile-title" class="text-lg font-semibold text-destructive">
      {i18n.t('Delete profile from this device?')}
    </h2>

    <p class="text-sm text-foreground">
      {i18n.t('Messages, contacts and settings on this device will be deleted. The PIN of this device is deleted with the profile.')}
    </p>

    <div class="rounded-md border border-warning/40 bg-warning/10 p-3 text-sm text-foreground">
      <p class="font-medium">{i18n.t('Make sure you have your seed phrase.')}</p>
      <p class="mt-1">
        {i18n.t('Only the seed phrase restores this profile and its wallet — on this or any other device. Without it access is lost for good.')}
      </p>
      {#if !statusState.isSeedSaved}
        <p class="mt-2 font-medium text-destructive">
          {i18n.t('The seed phrase of this profile was never confirmed as written down.')}
        </p>
        <button
          onclick={onSavePhrase}
          disabled={deleting}
          class="mt-2 rounded-md border border-border bg-card px-3 py-1.5 text-sm hover:bg-secondary disabled:opacity-50"
        >
          {i18n.t('Write down the seed phrase')}
        </button>
      {/if}
    </div>

    <div class="text-sm">
      {#if checking}
        <p class="text-muted-foreground">{i18n.t('Checking balances...')}</p>
      {:else if risk.assets.length > 0}
        <p class="font-medium text-destructive">{i18n.t('This profile holds funds:')}</p>
        <ul class="mt-1 space-y-0.5 font-mono text-xs">
          {#each risk.assets as a (a.symbol + a.chain)}
            <li>{a.amount} {a.symbol} <span class="text-muted-foreground">· {a.chain}</span></li>
          {/each}
        </ul>
        <p class="mt-1 text-xs text-muted-foreground">
          {i18n.t('They stay on the blockchain, but after deletion only the seed phrase gives access to them.')}
        </p>
      {:else if risk.unchecked === 0}
        <p class="text-muted-foreground">{i18n.t('No funds found on the accounts of this profile.')}</p>
      {/if}
      {#if !checking && risk.unchecked > 0}
        <p class="mt-1 text-xs text-warning">
          {i18n.t('Some networks did not answer: balances there could not be checked.')}
        </p>
      {/if}
      <p class="mt-1 text-xs text-muted-foreground">
        {i18n.t('Stauri cannot check NFTs. If the profile holds any, the same applies to them.')}
      </p>
    </div>

    <label class="flex items-start gap-2 text-sm">
      <input type="checkbox" bind:checked={phraseConfirmed} disabled={deleting} class="mt-0.5" />
      <span>{i18n.t('I have written down the seed phrase of this profile')}</span>
    </label>
    {#if risk.assets.length > 0 || risk.unchecked > 0}
      <label class="flex items-start gap-2 text-sm">
        <input type="checkbox" bind:checked={fundsConfirmed} disabled={deleting} class="mt-0.5" />
        <span>{i18n.t('I understand that without the seed phrase the funds of this profile are lost')}</span>
      </label>
    {/if}

    {#if failure}
      <p class="text-sm text-destructive" aria-live="polite">{failure}</p>
    {/if}

    <div class="mt-2 flex justify-end gap-2">
      <button
        onclick={onClose}
        disabled={deleting}
        class="rounded-md border border-border px-4 py-2 text-sm hover:bg-secondary disabled:opacity-50"
      >
        {i18n.t('Cancel')}
      </button>
      <button
        onclick={confirm}
        disabled={!canDelete}
        class="rounded-md bg-destructive px-4 py-2 text-sm font-medium text-destructive-foreground hover:opacity-90 disabled:cursor-not-allowed disabled:opacity-50"
      >
        {deleting ? i18n.t('Deleting...') : i18n.t('Delete profile')}
      </button>
    </div>
  </div>
</div>
