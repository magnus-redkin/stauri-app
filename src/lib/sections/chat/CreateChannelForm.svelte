<script lang="ts">
  /**
   * Channel creation form.
   *
   * New channels are created in the Logos format: a group with a name, a
   * description and optional members (Logos addresses). The Status format (the
   * AKK scheme: a community holding a single channel, with a kind) stays
   * available for channels that Status Desktop clients have to see.
   */
  import { onMount } from 'svelte';
  import { i18n } from '$lib/i18n';
  import { createAndOpenChannel, type ChannelFormat } from '$lib/stores/chatsStore.svelte';
  import { refreshLogosStatus } from '$lib/logos/client';

  /** Called to close the form after a successful creation. */
  let { onDone, panel = false }: { onDone?: () => void; panel?: boolean } = $props();

  let name = $state('');
  let description = $state('');
  let kind = $state<'news' | 'request' | 'issues'>('news');
  let members = $state('');
  let format = $state<ChannelFormat>('status');
  let logosAvailable = $state(false);
  let isSaving = $state(false);
  let error = $state('');

  onMount(async () => {
    // The Logos client opens after sign-in; ask the backend for its state
    // instead of trusting the cached module value.
    logosAvailable = (await refreshLogosStatus()) !== null;
    if (logosAvailable) format = 'logos';
  });

  async function submit() {
    if (isSaving) return;
    isSaving = true;
    error = '';
    const res =
      format === 'logos'
        ? await createAndOpenChannel({
            name,
            description,
            kind: 'news',
            format: 'logos',
            members: members.split(/[\s,;]+/).filter(Boolean),
          })
        : await createAndOpenChannel({ name, description, kind, format: 'status' });
    isSaving = false;
    if (!res.ok) {
      error = res.error || i18n.t('Failed to create channel');
      return;
    }
    name = '';
    description = '';
    members = '';
    onDone?.();
  }
</script>

<form
  class="{panel ? 'p-6 space-y-3 w-full max-w-xl' : 'p-3 space-y-2 border-b border-border bg-secondary/40'}"
  onsubmit={(e) => { e.preventDefault(); submit(); }}
>
  <select
    bind:value={format}
    aria-label={i18n.t('Format')}
    class="w-full h-9 border border-input rounded-md px-2 text-sm bg-background"
  >
    {#if logosAvailable}
      <option value="logos">{i18n.t('Logos: new format')}</option>
    {/if}
    <option value="status">{i18n.t('Status: compatible with Status Desktop')}</option>
  </select>
  {#if !logosAvailable}
    <p class="text-xs text-muted-foreground">
      {i18n.t('Logos client is not open: only the Status format is available')}
    </p>
  {/if}

  <input
    bind:value={name}
    placeholder={i18n.t('Channel name')}
    aria-label={i18n.t('Channel name')}
    class="w-full h-9 border border-input rounded-md px-3 text-sm bg-background"
  />
  <textarea
    bind:value={description}
    rows={panel ? 6 : 2}
    placeholder={format === 'logos' ? i18n.t('Description') : i18n.t('Description (up to 140 bytes)')}
    aria-label={format === 'logos' ? i18n.t('Description') : i18n.t('Description (up to 140 bytes)')}
    class="w-full border border-input rounded-md px-3 py-2 text-sm bg-background"
  ></textarea>

  {#if format === 'logos'}
    <textarea
      bind:value={members}
      rows="2"
      placeholder={i18n.t('Members (Logos addresses, optional)')}
      aria-label={i18n.t('Members (Logos addresses, optional)')}
      class="w-full border border-input rounded-md px-3 py-2 text-sm bg-background font-mono"
    ></textarea>
    <p class="text-xs text-muted-foreground">
      {i18n.t('Group name and description cannot be changed later')}
    </p>
  {:else}
    <select
      bind:value={kind}
      aria-label={i18n.t('Who can join')}
      class="w-full h-9 border border-input rounded-md px-2 text-sm bg-background"
    >
      <option value="news">{i18n.t('News: anyone joins, only author posts')}</option>
      <option value="request">{i18n.t('By request: only author posts')}</option>
      <option value="issues">{i18n.t('Issues: by request, everyone posts')}</option>
    </select>
  {/if}

  {#if error}
    <p class="text-xs text-destructive">{error}</p>
  {/if}

  <div class="flex gap-2">
    <button
      type="submit"
      disabled={isSaving}
      class="flex-1 h-8 rounded-md bg-primary text-primary-foreground text-xs disabled:opacity-50"
    >
      {isSaving ? i18n.t('Creating...') : i18n.t('Create channel')}
    </button>
    <button
      type="button"
      onclick={() => onDone?.()}
      class="h-8 px-3 rounded-md border border-border text-xs"
    >
      {i18n.t('Cancel')}
    </button>
  </div>
</form>
