<script lang="ts">
  /**
   * Right panel of the dApps section.
   *
   * The address bar at the top opens the entered dApp in a separate window (`dapp.rs`)
   * rather than inside this panel. A foreign interface gets no access to the component tree
   * or to IPC: its window is not listed in the capabilities, so `invoke` from a foreign
   * page does not work.
   *
   * Below the bar, while no provider is selected, sits the list of examples. It mixes three
   * kinds that look like one list to the user: a built-in screen (the directory), a real
   * external application, and an entry that only fills the provider address. The difference
   * is where the interface opens.
   *
   * Two providers, each with its own slot:
   *   * `communities` — a community directory; the provider returns addresses only, and the
   *     join request is sent by the app (`spectateCommunity`);
   *   * `feed` — a feed by URL; entries are read-only and links open through explicit
   *     buttons that show the full address.
   *
   * Markup returned by a provider never reaches `{@html}` (docs §9.5): only text and
   * individual links are rendered.
   */
  import { i18n } from '$lib/i18n';
  import { ScrollArea } from '$lib/components/ui/scroll-area/index.js';
  import { SvelteSet } from 'svelte/reactivity';
  import {
    dappsState,
    dappExamples,
    resetDappsView,
  } from '$lib/stores/dappsStore.svelte';
  import {
    feedsState,
    addFeed,
    loadFeeds,
    RSSHUB_MIRROR,
    FEED_EXAMPLES,
    TG_CHANNELS,
    normalizeFeedUrl,
  } from '$lib/stores/feedsStore.svelte';
  import {
    communitiesState,
    filteredEntries,
    loadCommunities,
    selectCommunity,
    openChannel,
    channelTree,
  } from '$lib/stores/communitiesStore.svelte';
  import JoinCommunity from './JoinCommunity.svelte';
  import { pluginsState, addDapp, closeDapp, removeDapp, PLUGIN_EXAMPLES } from '$lib/stores/pluginsStore.svelte';
  import { sendTheme } from '$lib/utils/pluginTheme';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { uiState } from '$lib/stores/uiStore.svelte';

  /**
   * The live plugin frame.
   *
   * The theme reaches it twice: `onload` for the first paint, and this effect
   * for every change made in Settings while the frame is up. A frame created
   * afterwards reads `?theme=` from its URL, which the store appends.
   */
  let frameEl = $state<HTMLIFrameElement | null>(null);

  $effect(() => {
    // Dependencies, read on purpose: the effect runs on a theme change and on a
    // new frame, and does nothing before the element exists.
    void uiState.theme;
    void pluginsState.frameUrl;
    if (frameEl) sendTheme(frameEl);
  });

  /**
   * Shortcuts the plugin page cannot handle itself.
   *
   * A cross-origin frame gets the keyboard first: Ctrl+Q pressed over the
   * plugin is seen there and never reaches this window, so the plugin forwards
   * the keystroke over the same bridge the theme uses. Only the frame that is
   * open may ask, and only for the shortcut below — the message is a name, not
   * code.
   */
  $effect(() => {
    const onMessage = (event: MessageEvent) => {
      if (!frameEl || event.source !== frameEl.contentWindow) return;
      const message = event.data;
      if (!message || message.protocol !== 2 || message.type !== 'shortcut') return;
      if (message.name === 'close') {
        void getCurrentWindow().close();
      }
    };
    window.addEventListener('message', onMessage);
    return () => window.removeEventListener('message', onMessage);
  });

  const entries = $derived(filteredEntries());


  /**
   * Communities expanded into a channel tree.
   *
   * `SvelteSet` is reactive on its own, so it is neither wrapped in `$state` nor
   * reassigned — reassigning would drop the subscriptions (the same reason as in
   * `ChatLeft`).
   */
  const expanded = new SvelteSet<string>();

  function toggleExpanded(id: string) {
    if (expanded.has(id)) expanded.delete(id);
    else expanded.add(id);
  }

  /** Channels of the selected community: categories and what is inside them. */
  const tree = $derived(channelTree(communitiesState.selected?.community));

  let channelError = $state('');

  /**
   * Whether the join form is open.
   *
   * Kept separate from `communitiesState` because it is interface state, not data. The form
   * itself is mounted only under the expanded community, so it never outlives its community.
   */
  let joining = $state(false);

  /**
   * The feed address input.
   *
   * Same principle: opening the provider puts the cursor in the field so a URL can be
   * pasted straight away — there is no other action on that screen.
   */
  let feedInput = $state<HTMLInputElement | null>(null);
  $effect(() => {
    if (dappsState.active === 'feed') feedInput?.focus();
  });

  /** Callback from `+page.svelte`: switch to the chat section and open the given chat. */
  let { onOpenChat }: { onOpenChat?: (chatId: string) => void } = $props();

  /**
   * Adds a feed and opens it in the chat list.
   *
   * Opening it is not decoration: adding a feed validates the address and, when it works,
   * creates a chat entry. Leaving the user on the provider panel would make them hunt for
   * what they just added.
   */
  async function submitFeed() {
    if (feedsState.isAdding) return;
    const res = await addFeed(dappsState.feedUrl);
    if (!res.ok) return;

    const raw = dappsState.feedUrl.trim();
    dappsState.feedUrl = '';
    // The key is what `normalizeFeedUrl` produced, not the text the user typed: a
    // `t.me/<name>` link becomes an RSSHub mirror route, and comparing the raw input
    // against stored keys never matched, so the section did not switch to the new chat.
    const added = normalizeFeedUrl(raw) ?? raw;
    onOpenChat?.(`feed:${added}`);
  }

  async function handleChannelClick(entry: any, channelId: string) {
    channelError = '';
    const res = await openChannel(entry, channelId);
    if (res.ok && res.chatId) onOpenChat?.(res.chatId);
    else if (!res.ok) channelError = res.error || i18n.t('Channel is not readable');
  }
</script>

<div class="h-full flex flex-col bg-card">
  {#if pluginsState.selected}
    <!--
      Common: the plugin's own page in a frame. The page is served by Rust from the dApp
      directory on its own origin with a per-session token, so the frame cannot reach the
      Stauri DOM; the sandbox attribute removes top navigation and popups as well.

      `allow-same-origin` is required, not optional. Without it the document gets the origin
      `null`, and the bundle — a module script with `crossorigin`, which is what Vite emits —
      is fetched as a cross-origin request and blocked by CORS: the panel stays blank. The
      frame is still a different origin from the application, which is the boundary that
      matters; the sandbox keeps blocking top navigation and popups.
    -->
    <div class="flex flex-col h-full min-h-0">
      <div class="shrink-0 p-3 border-b border-border flex items-center gap-2">
        <button
          onclick={() => closeDapp()}
          class="p-1.5 rounded-md border border-border hover:bg-secondary"
          aria-label={i18n.t('Back')}
          title={i18n.t('Back')}
        >
          ←
        </button>
        <span class="font-bold text-primary truncate">{pluginsState.selected.name}</span>
        <button
          onclick={() => pluginsState.selected && removeDapp(pluginsState.selected)}
          class="ml-auto text-xs text-muted-foreground hover:text-destructive"
        >
          {i18n.t('Remove')}
        </button>
      </div>
      {#if pluginsState.frameUrl}
        <iframe
          bind:this={frameEl}
          class="flex-1 w-full border-0 bg-background"
          src={pluginsState.frameUrl}
          title={pluginsState.selected.name}
          sandbox="allow-scripts allow-forms allow-same-origin allow-downloads"
          onload={() => frameEl && sendTheme(frameEl)}
        ></iframe>
      {:else}
        <p class="p-4 text-muted-foreground text-sm">{i18n.t('Opening...')}</p>
      {/if}
    </div>
  {:else if dappsState.active === null}
    <div class="flex-1 flex flex-col min-h-0">
      <div class="p-4 border-b border-border">
        <span class="font-bold text-lg text-primary">{i18n.t('Add a dApp')}</span>
        <p class="text-xs text-muted-foreground mt-1">
          {i18n.t('A manifest installs a plugin; any other address opens in its own window.')}
        </p>
      </div>

      <div class="p-2 border-b border-border space-y-2">
        <div class="flex gap-2">
          <input
            bind:value={pluginsState.addUrl}
            placeholder={i18n.t('dApp address (https://...)')}
            onkeydown={(e) => { if (e.key === 'Enter') addDapp(); }}
            class="flex-1 h-9 border border-input rounded-md px-3 text-sm bg-background"
          />
          <button
            onclick={() => addDapp()}
            disabled={pluginsState.isAdding || !pluginsState.addUrl.trim()}
            class="h-9 px-3 rounded-md bg-primary text-primary-foreground text-xs disabled:opacity-50 shrink-0"
          >
            {pluginsState.isAdding ? i18n.t('Adding...') : i18n.t('Add')}
          </button>
        </div>
        {#if pluginsState.error}
          <p class="text-xs text-destructive">{pluginsState.error}</p>
        {/if}
        <!-- Non-dismissible: a plugin runs sandboxed, an external dApp never reaches Stauri. -->
        <p class="text-[0.6875rem] text-muted-foreground">
          {i18n.t('Plugins run sandboxed inside Stauri; external dApps open in a separate window without access to Stauri or your keys.')}
        </p>
      </div>

      <div class="p-4 border-b border-border">
        <span class="font-bold text-primary">{i18n.t('Examples of dApps')}</span>
      </div>

      <ScrollArea class="flex-1 min-h-0">
        <div class="p-2 space-y-1">
          {#each PLUGIN_EXAMPLES as example (example.id)}
            <button
              onclick={() => { pluginsState.addUrl = example.url; }}
              class="w-full text-left p-3 rounded-md hover:bg-secondary transition-colors"
            >
              <div class="flex items-center gap-2">
                <span class="text-base shrink-0">{example.icon}</span>
                <span class="font-medium text-foreground truncate">{example.title}</span>
                <span class="text-[0.625rem] px-1.5 py-0.5 rounded bg-muted text-muted-foreground shrink-0">
                  {i18n.t('Plugin')}
                </span>
              </div>
              <div class="text-xs text-muted-foreground mt-0.5 line-clamp-2">{example.sub}</div>
            </button>
          {/each}
          {#each dappExamples.filter((example) => example.kind === 'external') as example (example.id)}
            <button
              onclick={() => { pluginsState.addUrl = example.url ?? ''; }}
              class="w-full text-left p-3 rounded-md hover:bg-secondary transition-colors"
            >
              <div class="flex items-center gap-2">
                <span class="text-base shrink-0">{example.icon}</span>
                <span class="font-medium text-foreground truncate">{i18n.t(example.title)}</span>
                <span class="text-[0.625rem] px-1.5 py-0.5 rounded bg-muted text-muted-foreground shrink-0">
                  {i18n.t('External')}
                </span>
              </div>
              <div class="text-xs text-muted-foreground mt-0.5 line-clamp-2">
                {i18n.t(example.subtitle)}
              </div>
            </button>
          {/each}
        </div>
      </ScrollArea>
    </div>

  {:else if dappsState.active === 'communities'}
    <div class="p-3 border-b border-border flex items-center gap-2">
      <!--
        Back to the examples. The section stays the same (`dapps`); only the inner screen
        changes, so this is a return inside the component rather than app navigation.
      -->
      <button
        onclick={() => resetDappsView()}
        class="p-1.5 rounded-md border border-border hover:bg-secondary shrink-0"
        aria-label={i18n.t('Back')}
        title={i18n.t('Back')}
      >
        ←
      </button>
      <div class="flex-1 min-w-0">
        <span class="font-bold text-primary">{i18n.t('Community directory')}</span>
        <p class="text-xs text-muted-foreground mt-1">
          {i18n.t('Addresses come from the provider. Joining is done by Stauri.')}
        </p>
      </div>
      <button
        onclick={() => loadCommunities(true)}
        disabled={communitiesState.isLoading}
        class="text-xs px-2 py-1 rounded-md border border-border hover:bg-secondary disabled:opacity-50 shrink-0"
        aria-label={i18n.t('Refresh')}
        title={i18n.t('Refresh')}
      >
        ⟳
      </button>
    </div>

    <div class="p-2 border-b border-border">
      <input
        bind:value={communitiesState.query}
        placeholder={i18n.t('Search communities')}
        class="w-full h-9 border border-input rounded-md px-3 text-sm bg-background"
      />
    </div>

    <ScrollArea class="flex-1 min-h-0">
      <div class="p-2">
        {#if entries.length === 0}
          <p class="p-4 text-muted-foreground text-sm italic">
            {communitiesState.isLoading ? i18n.t('Loading communities...') : i18n.t('No communities found')}
          </p>
        {:else}
          <div class="space-y-1">
            {#each entries as entry (entry.id)}
              <div>
                <!--
                  A community row. The button expands the tree instead of spectating
                  straight away: the user sees what is inside before anything is written to
                  the status-go database.
                -->
                <button
                  onclick={async () => {
                    toggleExpanded(entry.id);
                    if (!expanded.has(entry.id)) return;
                    // Expanding requires the description: without it there are no channels.
                    if (!entry.loaded) await selectCommunity(entry);
                    else if (!entry.joined && !entry.spectated) await selectCommunity(entry);
                  }}
                  class="w-full text-left p-3 rounded-md hover:bg-secondary transition-colors {communitiesState.selected?.id === entry.id ? 'bg-secondary' : ''}"
                  aria-expanded={expanded.has(entry.id)}
                >
                  <div class="flex items-center gap-2">
                    <span class="shrink-0 text-muted-foreground text-xs">
                      {expanded.has(entry.id) ? '▾' : '▸'}
                    </span>
                    <span class="text-primary text-xs font-bold">◇</span>
                    <span class="font-medium text-foreground truncate">
                      {entry.name || entry.id.slice(0, 12) + '…'}
                    </span>
                    {#if entry.joined}
                      <span class="text-[0.625rem] px-1.5 py-0.5 rounded bg-primary/10 text-primary shrink-0">
                        {i18n.t('Joined')}
                      </span>
                    {/if}
                  </div>
                  <div class="text-xs text-muted-foreground truncate mt-0.5 pl-5">
                    {#if !entry.loaded}
                      {i18n.t('Loading description...')}
                    {:else}
                      {entry.access === 'open'
                        ? i18n.t('Open')
                        : entry.access === 'token'
                          ? i18n.t('Token gated')
                          : i18n.t('By request')}
                      {#if entry.activeMembersCount}
                        · {entry.activeMembersCount} {i18n.t('members')}
                      {/if}
                    {/if}
                  </div>
                </button>

                {#if expanded.has(entry.id) && communitiesState.selected?.id === entry.id}
                  <div class="pl-6 pr-2 pb-2 space-y-1">
                    {#if communitiesState.isBusy}
                      <p class="text-xs text-muted-foreground italic px-2 py-1">
                        {i18n.t('Loading channels...')}
                      </p>
                    {:else if tree.length === 0}
                      <p class="text-xs text-muted-foreground italic px-2 py-1">
                        {i18n.t('No channels')}
                      </p>
                    {:else}
                      {#each tree as group (group.id)}
                        {#if group.name}
                          <p class="text-[0.625rem] font-semibold uppercase tracking-wide text-muted-foreground px-2 pt-1">
                            {group.name}
                          </p>
                        {/if}
                        {#each group.channels as channel (channel.id)}
                          <button
                            onclick={() => handleChannelClick(entry, channel.id)}
                            disabled={communitiesState.isBusy || !channel.canView}
                            class="w-full text-left px-2 py-1.5 rounded-md hover:bg-secondary transition-colors disabled:opacity-50 flex items-center gap-2"
                          >
                            <span class="text-primary text-xs shrink-0">#</span>
                            <span class="text-sm text-foreground truncate">{channel.name}</span>
                            {#if channel.tokenGated}
                              <span class="text-[0.625rem] text-muted-foreground shrink-0">
                                {i18n.t('Token gated')}
                              </span>
                            {:else if !channel.canView}
                              <span class="text-[0.625rem] text-muted-foreground shrink-0">
                                {i18n.t('Hidden until you join')}
                              </span>
                            {:else if !channel.canPost}
                              <span class="text-[0.625rem] text-muted-foreground shrink-0">
                                {i18n.t('Read only')}
                              </span>
                            {/if}
                          </button>
                        {/each}
                      {/each}
                    {/if}

                    {#if channelError}
                      <p class="text-xs text-destructive px-2">{channelError}</p>
                    {/if}

                    <!--
                      Joining is a separate action: without it channels can be read but not
                      written to, and a join request needs a choice of addresses and a
                      password.
                    -->
                    {#if !entry.joined}
                      <button
                        onclick={() => { joining = !joining; }}
                        class="w-full text-left px-2 py-1.5 rounded-md text-xs text-primary hover:bg-secondary transition-colors"
                        aria-expanded={joining}
                      >
                        {joining
                          ? i18n.t('Cancel')
                          : i18n.t('Join community to post') + ' →'}
                      </button>

                      {#if joining}
                        <!--
                          The form prepares itself on mount (addresses and the token gate
                          check); the parent does not need to know its internal state.
                        -->
                        <JoinCommunity onDone={() => { joining = false; }} />
                      {/if}
                    {/if}
                  </div>
                {/if}
              </div>
            {/each}
          </div>
        {/if}
      </div>
    </ScrollArea>

  {:else if dappsState.active === 'feed'}
    <div class="p-3 border-b border-border flex items-center gap-2">
      <!--
        The same return as in the directory: without it the feed can only be left by
        clicking the section icon again. Two back buttons in one component should not behave
        differently.
      -->
      <button
        onclick={() => resetDappsView()}
        class="p-1.5 rounded-md border border-border hover:bg-secondary shrink-0"
        aria-label={i18n.t('Back')}
        title={i18n.t('Back')}
      >
        ←
      </button>
      <div class="flex-1 min-w-0">
        <span class="font-bold text-primary">{i18n.t('Channel feed')}</span>
        <p class="text-xs text-muted-foreground mt-1">
          {i18n.t('Only text is shown. Links open separately and show the full address.')}
        </p>
      </div>
    </div>

    <div class="p-3 border-b border-border space-y-2">
      <div class="flex gap-2">
        <input
          bind:value={dappsState.feedUrl}
          bind:this={feedInput}
          placeholder={i18n.t('RSS/Atom URL or a Telegram link (t.me/...)')}
          onkeydown={(e) => { if (e.key === 'Enter') submitFeed(); }}
          class="flex-1 h-9 border border-input rounded-md px-3 text-sm bg-background"
        />
        <button
          onclick={submitFeed}
          disabled={feedsState.isAdding || !dappsState.feedUrl.trim()}
          class="h-9 px-3 rounded-md bg-primary text-primary-foreground text-xs disabled:opacity-50 shrink-0"
        >
          {feedsState.isAdding ? i18n.t('Checking...') : i18n.t('Add')}
        </button>
      </div>

      <!--
        The error is the answer "this is not a feed": an HTML page, a 404, a Cloudflare
        interstitial or an empty document. The line below it says what to do next instead of
        merely stating the failure.
      -->
      {#if feedsState.error}
        <p class="text-xs text-destructive">{feedsState.error}</p>
        <p class="text-[0.6875rem] text-muted-foreground">
          {i18n.t('The address must return RSS or Atom, or be a Telegram channel link. Use a feed source such as RSSHub for networks that do not publish one.')}
        </p>
      {/if}

      <!--
        Mirror note: `rsshub.app` no longer serves feeds to programs, so route links taken
        from its catalogue do not work on their own. They are rewritten automatically, but
        the user should see where the request goes — and know that only some routes of the
        mirror are alive.
      -->
      <p class="text-[0.6875rem] text-muted-foreground">
        {i18n.t('RSSHub links (rsshub.app) are sent through a mirror, {mirror}. Telegram channel links are converted to that mirror automatically; some networks need keys and currently fail.', { mirror: RSSHUB_MIRROR })}
      </p>

      <p class="text-[0.6875rem] text-muted-foreground">
        {i18n.t('A working feed is added to the chat list as an external source.')}
      </p>

      <!--
        Examples sit below the field rather than in a tooltip: they are meant to be tried by
        hand, not read. A click fills the field; Enter then adds the feed to the chat list.
      -->
      <div class="pt-2 border-t border-border">
        <p class="text-[0.6875rem] font-semibold uppercase tracking-wide text-muted-foreground mb-1">
          {i18n.t('TG channels')}
        </p>
        <div class="space-y-0.5">
          {#each TG_CHANNELS as channel (channel)}
            <button
              onclick={() => { dappsState.feedUrl = channel; feedInput?.focus(); }}
              class="block w-full text-left text-[0.6875rem] text-primary hover:underline truncate"
              title={channel}
            >
              {channel}
            </button>
          {/each}
        </div>
      </div>

      <div class="pt-2 border-t border-border">
        <p class="text-[0.6875rem] font-semibold uppercase tracking-wide text-muted-foreground mb-1">
          {i18n.t('RSS examples')}
        </p>
        <div class="space-y-0.5">
          {#each FEED_EXAMPLES as example (example)}
            <button
              onclick={() => { dappsState.feedUrl = example; feedInput?.focus(); }}
              class="block w-full text-left text-[0.6875rem] text-primary hover:underline truncate"
              title={example}
            >
              {example}
            </button>
          {/each}
        </div>
      </div>
    </div>
  {/if}
</div>
