<script lang="ts">
  /**
   * Default right panel of the Chat section, also opened by the magnifier in the
   * left panel.
   *
   * The list comes from `roster`, the same module the chat list and the pickers
   * use, in the `full` presentation: each row is a name and the beginning of its
   * last message. Search covers only actual contacts and channels — the ones the
   * user can write to right now. An unaccepted or rejected request is not a
   * contact, and offering it here would promise a conversation that cannot open;
   * incoming requests have their own block above the list, with Accept/Reject.
   */
  import { onMount } from 'svelte';
  import { i18n } from '$lib/i18n';
  import {
    chatsState,
    selectChat,
    setRightPanel,
    acceptIncomingAndOpen,
    rejectRequest,
    loadChats,
  } from '$lib/stores/chatsStore.svelte';
  import { statusState } from '$lib/stores/statusStore.svelte';
  import { isIncomingRequest } from '$lib/status/contactState';
  import { contactsState } from '$lib/stores/contactsStore.svelte';
  import { loadRoster, rosterEntries, secondLine, type RosterEntry } from '$lib/stores/roster.svelte';
  import { getDisplayName } from '$lib/utils/user';
  import { ScrollArea } from '$lib/components/ui/scroll-area/index.js';

  let query = $state('');
  let inputEl = $state<HTMLInputElement | null>(null);

  /**
   * Whether the layout is narrow.
   *
   * A wide screen already shows accepted contacts on the left, so the right panel
   * keeps only the search field. A narrow screen (desktop ≤ 768px and Android) has a
   * single panel, so the list appears below the field.
   */
  let narrow = $state(false);
  $effect(() => {
    const mq = window.matchMedia('(max-width: 768px)');
    const update = () => (narrow = mq.matches);
    update();
    mq.addEventListener('change', update);
    return () => mq.removeEventListener('change', update);
  });

  /** Incoming requests not yet accepted, shown as the first rows of the list. */
  const incoming = $derived(contactsState.items.filter((c: any) => isIncomingRequest(c)));

  const q = $derived(query.trim().toLowerCase());

  /** All contacts and channels as one flat list, sorted by name. */
  const rows = $derived(rosterEntries());

  /** Rows to show: the whole list, narrowed by the query when there is one. */
  const matched = $derived(
    q
      ? rows.filter(
          (r) =>
            r.name.toLowerCase().includes(q) ||
            r.id.toLowerCase().includes(q) ||
            (r.address ?? '').toLowerCase().includes(q)
        )
      : rows
  );

  onMount(() => {
    // force: request state changes on Accept and on incoming signals. Without a
    // reload an accepted contact keeps the red cross from a previous snapshot.
    void loadRoster(true);
    queueMicrotask(() => inputEl?.focus());
  });

  function openRow(row: RosterEntry) {
    if (row.kind === 'channel') {
      setRightPanel('chat');
      selectChat(row.id);
      return;
    }
    // A contact maps to its chat. A Status contact's chat carries the contact
    // key as id; a Logos contact's chat is the Logos direct conversation. If
    // the chat is not in the list yet, reload the list first.
    const id = row.chatId ?? row.id;
    const open = () => {
      setRightPanel('chat');
      selectChat(id);
    };
    if (chatsState.items.some((c) => c.id === id)) open();
    else loadChats(true).then(open);
  }
</script>

<div class="h-full flex flex-col bg-card">
  <!-- The padding above the title matches the other three chat panels. -->
  <div class="p-6 pb-3 border-b border-border space-y-3">
    <h2 class="text-lg font-semibold text-foreground">{i18n.t('Search contact')}</h2>
    <input
      bind:this={inputEl}
      bind:value={query}
      type="search"
      placeholder={i18n.t('Name or address')}
      aria-label={i18n.t('Search contact')}
      class="w-full h-10 border border-input rounded-md px-3 text-sm bg-background"
    />
  </div>

  {#if narrow}
  <ScrollArea class="flex-1 min-h-0">
    {#each incoming as c (c.id)}
      <div class="mx-2 mt-2 p-3 rounded-md border border-warning/30 bg-warning/10 flex items-center gap-2">
        <div class="min-w-0 flex-1">
          <div class="font-medium truncate">{getDisplayName(c)}</div>
          <div class="text-xs text-warning">{i18n.t('Contact request')}</div>
        </div>
        <button
          type="button"
          onclick={() => acceptIncomingAndOpen(c.id)}
          class="shrink-0 h-9 px-3 rounded-md bg-primary text-primary-foreground text-sm"
        >{i18n.t('Accept')}</button>
        <button
          type="button"
          onclick={() => statusState.backendRunning && rejectRequest({ id: c.id } as any, c.id)}
          class="shrink-0 h-9 px-3 rounded-md border border-border text-sm"
        >{i18n.t('Reject')}</button>
      </div>
    {/each}

    {#if contactsState.isLoading}
      <p class="px-4 py-2 text-muted-foreground text-sm">{i18n.t('Loading contacts...')}</p>
    {:else if matched.length === 0}
      <p class="px-4 py-2 text-muted-foreground text-sm italic">{i18n.t('No contacts found')}</p>
    {:else}
      <div class="p-2 space-y-1">
        {#each matched as row (row.key)}
          <button
            type="button"
            onclick={() => openRow(row)}
            class="w-full text-left p-3 rounded-md hover:bg-secondary transition-colors flex items-center gap-2"
          >
            <div class="min-w-0 flex-1">
              <div class="font-medium truncate">{row.name}</div>
              {#if secondLine(row, 'full')}
                <div class="text-xs text-muted-foreground truncate">{secondLine(row, 'full')}</div>
              {/if}
            </div>
            {#if row.kind === 'contact'}
              <span class="shrink-0 text-muted-foreground" aria-label={i18n.t('Contact')} title={i18n.t('Contact')}>👤</span>
            {/if}
          </button>
        {/each}
      </div>
    {/if}
  </ScrollArea>
  {/if}
</div>
