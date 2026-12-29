<script lang="ts">
  /**
   * Right panel for inviting a contact: QR code and profile key.
   *
   * The key comes from the login (`compressedKey`, format `zQ3…`). A full
   * `status.app/u/<payload>#<key>` link can only be built from a payload whose
   * format is confirmed; until then the key itself is shown with a QR code. It is
   * the same key that follows `#` in a SIM link, and SIM adds a contact by it.
   */
  import { onMount } from 'svelte';
  import { i18n } from '$lib/i18n';
  import { statusState } from '$lib/stores/statusStore.svelte';
  import { refreshLogosStatus } from '$lib/logos/client';
  import QrCode from '$lib/components/QrCode.svelte';

  const key = $derived(statusState.compressedKey);
  let copied = $state(false);
  /** Logos address (new format) of this profile, empty when the client is closed. */
  let logosAddress = $state('');
  let logosCopied = $state(false);

  onMount(async () => {
    logosAddress = (await refreshLogosStatus())?.address ?? '';
  });

  async function copyLogos() {
    try {
      await navigator.clipboard.writeText(logosAddress);
      logosCopied = true;
      setTimeout(() => (logosCopied = false), 1500);
    } catch {
      // Clipboard unavailable: the address is on screen anyway.
    }
  }

  async function copyKey() {
    try {
      await navigator.clipboard.writeText(key);
      copied = true;
      setTimeout(() => (copied = false), 1500);
    } catch {
      // Clipboard unavailable: the key is on screen anyway.
    }
  }
</script>

<!-- The padding above the title is shared by all four chat panels (p-6). -->
<div class="flex-1 min-h-0 flex flex-col items-center p-6 gap-5 overflow-auto">
  <h2 class="text-lg font-semibold text-foreground">{i18n.t('My address on the network')}</h2>

  {#if key}
    <QrCode value={key} size={220} />
    <p class="text-xs text-muted-foreground text-center max-w-sm">
      {i18n.t('Scan this code in SIM or send the key to add you as a contact.')}
    </p>
    <div class="w-full max-w-md flex gap-2 items-center">
      <code class="flex-1 min-w-0 truncate text-xs bg-secondary rounded-md px-3 py-2 font-mono">{key}</code>
      <button
 onclick={copyKey}
 class="shrink-0 h-8 px-3 rounded-md bg-primary text-primary-foreground text-xs font-medium"
      >
 {copied ? i18n.t('Copied') : i18n.t('Copy')}
      </button>
    </div>
  {:else}
    <p class="text-sm text-muted-foreground">{i18n.t('Profile key is not loaded yet')}</p>
  {/if}

  {#if logosAddress}
    <h2 class="text-lg font-semibold text-foreground mt-4">{i18n.t('My Logos address')}</h2>
    <p class="text-xs text-muted-foreground text-center max-w-sm">
      {i18n.t('Give this address to add you to a Logos chat or a group.')}
    </p>
    <div class="w-full max-w-md flex gap-2 items-center">
      <code class="flex-1 min-w-0 truncate text-xs bg-secondary rounded-md px-3 py-2 font-mono">{logosAddress}</code>
      <button
        onclick={copyLogos}
        class="shrink-0 h-8 px-3 rounded-md bg-primary text-primary-foreground text-xs font-medium"
      >
        {logosCopied ? i18n.t('Copied') : i18n.t('Copy')}
      </button>
    </div>
  {/if}
</div>
