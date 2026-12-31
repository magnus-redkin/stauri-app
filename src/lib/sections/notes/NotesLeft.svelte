<script lang="ts">
  /**
   * Left panel of the Notes section: search, the list and the "New note" action.
   *
   * Notes come from the core module (`notes_sync.rs`); the list shows the merged
   * state, tombstones excluded. Refreshing happens on entering the section and on
   * `notes-changed`, not by a button.
   */
  import { onMount } from 'svelte';
  import { i18n } from '$lib/i18n';
  import { ScrollArea } from '$lib/components/ui/scroll-area/index.js';
  import { NEW_NOTE, notesState } from '$lib/stores/notesStore.svelte';
  import { notesLogosAddDevice } from '$lib/notes/api';
  import { refreshLogosStatus } from '$lib/logos/client';
  import { formatError } from '$lib/utils/errors';

  /**
   * Devices panel: the Logos address of this device and a field to add another
   * device to the Logos notes group. Logos identity is per installation, so a
   * second device of the same profile has its own address and is added once.
   */
  let devicesOpen = $state(false);
  let logosAddress = $state('');
  let deviceAddress = $state('');
  let addingDevice = $state(false);
  let deviceMessage = $state('');
  let deviceError = $state('');
  let addressCopied = $state(false);

  onMount(async () => {
    logosAddress = (await refreshLogosStatus())?.address ?? '';
  });

  async function copyAddress() {
    try {
      await navigator.clipboard.writeText(logosAddress);
      addressCopied = true;
      setTimeout(() => (addressCopied = false), 1500);
    } catch {
      // Clipboard unavailable: the address is on screen anyway.
    }
  }

  async function addDevice() {
    const address = deviceAddress.trim();
    if (!address || addingDevice) return;
    addingDevice = true;
    deviceMessage = '';
    deviceError = '';
    try {
      await notesLogosAddDevice(address);
      deviceAddress = '';
      deviceMessage = i18n.t('Device added');
    } catch (e) {
      deviceError = formatError(e);
    } finally {
      addingDevice = false;
    }
  }

  const visible = $derived(
    notesState.notes
      .filter((n) => !n.deleted)
      .filter((n) => {
        const q = notesState.query.trim().toLowerCase();
        if (!q) return true;
        return (
          n.title.toLowerCase().includes(q) ||
          n.body.toLowerCase().includes(q) ||
          n.tags.some((t) => t.toLowerCase().includes(q))
        );
      })
  );

  function preview(note: { body: string; title: string }): string {
    const text = note.body.trim() || note.title.trim() || i18n.t('Untitled');
    return text.length > 80 ? `${text.slice(0, 80)}…` : text;
  }

  function date(ms: number): string {
    if (!ms) return '';
    try {
      return new Date(ms).toLocaleDateString();
    } catch {
      return '';
    }
  }
</script>

<div class="flex flex-col h-full border-r border-border bg-card">
  <div class="p-4 border-b border-border flex justify-between items-center">
    <span class="font-bold text-lg text-primary">{i18n.t('Notes')}</span>
    <div class="flex items-center gap-1">
      <button
        type="button"
        onclick={() => (devicesOpen = !devicesOpen)}
        class="text-xs px-2 py-1 rounded border border-border hover:bg-secondary"
        title={i18n.t('Devices')}
      >
        {i18n.t('Devices')}
      </button>
      <button
        type="button"
        onclick={() => (notesState.selectedId = NEW_NOTE)}
        class="text-xs px-2 py-1 bg-primary text-primary-foreground rounded hover:opacity-90"
      >
        {i18n.t('New note')}
      </button>
    </div>
  </div>

  {#if devicesOpen}
    <div class="p-3 border-b border-border space-y-2 text-xs">
      {#if logosAddress}
        <p class="text-muted-foreground">{i18n.t('Logos address of this device')}</p>
        <div class="flex gap-1 items-center">
          <code class="flex-1 min-w-0 truncate bg-secondary rounded px-2 py-1 font-mono">{logosAddress}</code>
          <button
            type="button"
            onclick={copyAddress}
            class="h-7 px-2 rounded border border-border hover:bg-secondary shrink-0"
          >
            {addressCopied ? i18n.t('Copied') : i18n.t('Copy')}
          </button>
        </div>
        <p class="text-muted-foreground">
          {i18n.t('Add the other device address to share notes with it.')}
        </p>
        <div class="flex gap-1 items-center">
          <input
            bind:value={deviceAddress}
            placeholder={i18n.t('Other device Logos address')}
            aria-label={i18n.t('Other device Logos address')}
            class="flex-1 min-w-0 h-7 border border-input rounded px-2 bg-background font-mono"
          />
          <button
            type="button"
            onclick={addDevice}
            disabled={addingDevice || !deviceAddress.trim()}
            class="h-7 px-2 rounded bg-primary text-primary-foreground disabled:opacity-50 shrink-0"
          >
            {i18n.t('Add')}
          </button>
        </div>
        {#if deviceError}
          <p class="text-destructive">{deviceError}</p>
        {:else if deviceMessage}
          <p class="text-muted-foreground">{deviceMessage}</p>
        {/if}
      {:else}
        <p class="text-muted-foreground">{i18n.t('The Logos client is not open')}</p>
      {/if}
    </div>
  {/if}

  <div class="p-2 border-b border-border">
    <input
      bind:value={notesState.query}
      placeholder={i18n.t('Search notes')}
      class="w-full h-9 border border-input rounded-md px-3 text-sm bg-background"
    />
  </div>

  <ScrollArea class="flex-1 min-h-0">
    {#if notesState.loading && !notesState.loaded}
      <p class="p-4 text-muted-foreground text-sm">{i18n.t('Loading notes...')}</p>
    {:else if visible.length === 0}
      <p class="p-4 text-muted-foreground text-sm italic">{i18n.t('No notes yet')}</p>
    {:else}
      <div class="p-2 space-y-1">
        {#each visible as note (note.id)}
          <button
            type="button"
            onclick={() => (notesState.selectedId = note.id)}
            class="w-full text-left p-3 rounded-md hover:bg-secondary transition-colors {notesState.selectedId === note.id
              ? 'bg-secondary'
              : ''}"
          >
            <div class="flex items-center justify-between gap-2">
              <span class="font-medium truncate">{note.title || i18n.t('Untitled')}</span>
              <span class="text-xs text-muted-foreground shrink-0">{date(note.updated_at)}</span>
            </div>
            <div class="text-xs text-muted-foreground truncate mt-1">{preview(note)}</div>
          </button>
        {/each}
      </div>
    {/if}
  </ScrollArea>
</div>
