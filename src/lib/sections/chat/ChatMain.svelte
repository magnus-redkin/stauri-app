<script lang="ts">
  import { i18n } from '$lib/i18n';
  import { ScrollArea } from '$lib/components/ui/scroll-area/index.js';
  import { SvelteMap, SvelteSet } from 'svelte/reactivity';
  import { untrack } from 'svelte';
  import { getChatMessages, isReply } from '$lib/status/messaging';
  import { statusState } from '$lib/stores/statusStore.svelte';
import {
  addMembers,
  deleteMessage,
  editMessage,
  listMessages,
  sendMessage,
} from '$lib/chat/api';
import { isLogosChat, messageToView } from '$lib/chat/view';
  import { scenarioLog, short } from '$lib/utils/scenario';
  import { channelInviteLink } from '$lib/status/invite';
  import { canRecord, canComment } from '$lib/status/channelRights';
  import { chatsState, acceptRequestAndOpen, rejectRequest } from '$lib/stores/chatsStore.svelte';
  import { feedsState, feedUrlFromChatId, refreshFeed, FEED_REFRESH_MS } from '$lib/stores/feedsStore.svelte';
  import { formatMessageText, getDisplayName, samePublicKey } from '$lib/utils/user';
  import { formatError } from '$lib/utils/errors';
  import { debug, error } from '$lib/utils/log';
  import { stickToBottom, type StickToBottom } from '$lib/utils/stickToBottom';
  import { autoGrow } from '$lib/utils/autoGrow';
  import {
    canEditMessage,
    deleteMode,
    forwardTargets,
    forwardText,
    isShown,
    messagesFingerprint,
    PENDING_ID_PREFIX,
  } from '$lib/utils/messageActions';
  import { invoke } from '@tauri-apps/api/core';
  import {
    pendingJoinRequests,
    acceptJoinRequest,
    declineJoinRequest,
    type PendingJoinRequest,
  } from '$lib/status/akk';
  import CommentsPage from './CommentsPage.svelte';
  import ContactInvitePanel from './ContactInvitePanel.svelte';
  import JoinInvitePanel from './JoinInvitePanel.svelte';
  import CreateChannelPanel from './CreateChannelPanel.svelte';
  import ContactsSearchPanel from './ContactsSearchPanel.svelte';
  import ContextMenu, { type MenuItem } from '$lib/components/ContextMenu.svelte';
  import ConfirmDialog from '$lib/components/ConfirmDialog.svelte';
  import { buildMenu } from '$lib/utils/contextMenu';
  import type { ChatItem } from './ChatLeft.svelte';
  import ForwardDialog from './ForwardDialog.svelte';

  let messages = $state<any[]>([]);

  /** The node returns messages newest first; the feed renders top to bottom. */
  const byTime = (a: any, b: any) =>
    (Number(a.clock ?? 0) || Number(a.whisperTimestamp ?? 0)) -
    (Number(b.clock ?? 0) || Number(b.whisperTimestamp ?? 0));
  /**
   * Sets the feed from a fetch: shown records only, oldest first.
   *
   * @remarks
   * Deleted messages stay in the node's answer with a flag (see `isShown`).
   */
  function setMessages(list: any[]) {
    messages = list.filter(isShown).sort(byTime);
  }

  /**
   * Id of the chat whose history this screen shows, or `null` when it shows none.
   *
   * @remarks
   * The effects below depend on this string, not on `chatsState.selected`. The
   * selected chat is a copy of a list row and is replaced with a fresh object
   * whenever a contact update arrives (see `applyContacts`) — the id stays the
   * same. Depending on the object reloaded the whole history on every such
   * update: the feed blanked, showed the loader and jumped. A `$derived` that
   * yields the same string does not re-run its dependents.
   */
  const feedChatId = $derived.by(() => {
    const chat = chatsState.selected;
    if (!chat || chat.isPendingRequest || chat.type === 'external' || !statusState.backendRunning) {
      return null;
    }
    return chat.id;
  });

  /**
   * Messages of a chat through the adapter of its format: status-go for a Status
   * chat, the Messaging domain module (Logos client) for a Logos chat. The
   * result is in the status-go shape the feed renders.
   */
  const feedBackend = $derived(chatsState.selected?.backend ?? 'status');
  async function fetchMessages(id: string): Promise<{ messages: any[] }> {
    if (feedBackend === 'logos') {
      const page = await listMessages(id, 200, '');
      return { messages: page.messages.map(messageToView) };
    }
    return await getChatMessages(id);
  }

  /**
   * Applies a fresh fetch of the open chat without clearing the feed first.
   *
   * @param list - Messages as the node returns them, newest first.
   * @param always - Replace even when nothing new arrived at the end (a signal
   *   may carry an edit or an accepted request, which keep the count and the
   *   newest id).
   * @returns Whether a new message arrived at the end.
   * @remarks
   * The comparison runs on the sorted list. The node returns newest first, the
   * feed is oldest first; comparing the feed's last item with the reply's last
   * item compared the newest with the oldest message, saw a change on every poll
   * and replaced the feed every ten seconds.
   */
  function applyFetched(list: any[], always: boolean): boolean {
    const next = list.filter(isShown).sort(byTime);
    const newestNow = messages[messages.length - 1]?.id;
    const newestNext = next[next.length - 1]?.id;
    const arrived = newestNow !== newestNext;
    // The fingerprint also catches an edit or a deletion in the middle of the feed,
    // which keep both the count and the newest id.
    if (always || messagesFingerprint(next) !== messagesFingerprint(messages)) messages = next;
    if (arrived) noteIncoming();
    return arrived;
  }

  /** System events hidden in a direct chat: the request is already shown as a card. */
  const HIDDEN_CONTENT = new Set([15, 16]); // MUTUAL_EVENT_SENT, MUTUAL_EVENT_ACCEPTED
  const CONTACT_REQUEST = 11;

  /** Direct chat messages in time order, without system events. */
  const directMessages = $derived(
    messages.filter((m) => !HIDDEN_CONTENT.has(Number(m.contentType)))
  );

  /** Viewport of the message history; bound from ScrollArea. */
  let viewport = $state<HTMLElement | null>(null);
  let stick: StickToBottom | null = null;
  /** New messages arrived while the user was reading above the end. */
  let hasUnseen = $state(false);

  /**
   * Keeps the history pinned to its end while the user is there.
   *
   * @remarks
   * Scrolling once after the messages are set lands short: avatars and long text
   * lay out afterwards and push the last message below the edge. `stickToBottom`
   * follows every growth of the content while the feed is pinned, and stops when
   * the user scrolls up to read.
   */
  $effect(() => {
    const el = viewport;
    if (!el) return;
    const s = stickToBottom(el, {
      onPinnedChange: (pinned) => {
        if (pinned) hasUnseen = false;
      },
    });
    stick = s;
    return () => {
      s.destroy();
      if (stick === s) stick = null;
    };
  });

  /** Goes to the end of the feed and follows it: chat opened, own message sent. */
  function scrollToEnd() {
    hasUnseen = false;
    stick?.pin();
  }

  /** A message arrived from the network: followed if pinned, flagged otherwise. */
  function noteIncoming() {
    if (stick && !stick.pinned) hasUnseen = true;
  }
  let inputText = $state('');

  /** Post whose comments are open on a separate page. `null` means the feed. */
  let openPostId = $state<string | null>(null);

  /** Join requests awaiting the author's decision. */
  let joinRequests = $state<PendingJoinRequest[]>([]);

  /**
   * Loads pending join requests for the selected channel.
   *
   * @remarks
   * Requests are only relevant to the channel author, the one who can decide them.
   * They are reloaded when the chat changes; a failure yields an empty list (see
   * akk.ts).
   */
  /** Community whose join requests the user may decide, or `null`. A string, for the reason given at {@link feedChatId}. */
  const managedCommunityId = $derived.by(() => {
    const chat = chatsState.selected;
    if (!chat || chat.type !== 'community' || !chat.communityId || !statusState.backendRunning) return null;
    const canManage = chatsState.communities.find((c) => c.id === chat.communityId)?.canManageUsers;
    return canManage ? chat.communityId : null;
  });

  $effect(() => {
    const id = managedCommunityId;
    if (!id) {
      joinRequests = [];
      return;
    }
    pendingJoinRequests(id).then((list) => {
      if (managedCommunityId === id) joinRequests = list;
    });
  });

  /**
   * Accepts or declines a join request, then reloads the pending list.
   *
   * @param request - The pending join request to decide on.
   * @param accept - `true` to accept, `false` to decline.
   */
  async function decide(request: PendingJoinRequest, accept: boolean) {
    if (!statusState.backendRunning || !chatsState.selected?.communityId) return;
    try {
      const decision = accept ? 'accept' : 'decline';
      scenarioLog('create-request', `owner-${decision}`, { request: short(request.id) });
      if (accept) await acceptJoinRequest(request.id);
      else await declineJoinRequest(request.id);
      joinRequests = await pendingJoinRequests(chatsState.selected.communityId);
      scenarioLog('create-request', `owner-${decision}-done`, { left: joinRequests.length });
    } catch (e) {
      error(`[chat] decide join request failed`, e);
      statusState.errorMsg = formatError(e);
    }
  }
  let isLoading = $state(false);

  /** Whether the channel "⋯" menu is open. It opens by button, not by right click. */
  let menuOpen = $state(false);
  let menuNotice = $state('');

  /**
   * Copies a link to the channel.
   *
   * @remarks
   * status-go has no per-message link (`DeepLink` only knows channels), so the
   * link points to the channel as a whole: SIM opens the channel, and the post can
   * be found in Stauri by its text. This limitation is deliberate.
   */
  async function copyPostLink() {
    const chat = chatsState.selected;
    if (!chat?.communityId) return;
    const channelId = chat.id.slice(chat.communityId.length);
    const link = channelInviteLink(channelId, chat.communityId);
    try {
      await navigator.clipboard.writeText(link);
      menuNotice = 'Ссылка скопирована';
    } catch (e) {
      menuNotice = 'Не удалось скопировать';
      error('[chat] copy post link failed', e);
    }
    setTimeout(() => (menuNotice = ''), 2500);
  }

  /**
   * Copies the channel invite link.
   *
   * The link is built from the channel UUID and the community key
   * (`channelInviteLink`). The community key is the same one as in `communityId`:
   * an AKK channel lives in a single service community, so that community's key is
   * effectively the channel key.
   */
  async function copyInvite() {
    menuOpen = false;
    const chat = chatsState.selected;
    if (!chat?.communityId) return;
    const channelId = chat.id.slice(chat.communityId.length);
    const link = channelInviteLink(channelId, chat.communityId);
    try {
      await navigator.clipboard.writeText(link);
      menuNotice = 'Ссылка скопирована';
      scenarioLog('create-auto', 'invite-copied', { channel: short(channelId) });
    } catch (e) {
      menuNotice = 'Не удалось скопировать';
      error('[chat] copy invite failed', e);
    }
    setTimeout(() => (menuNotice = ''), 2500);
  }
  /** Shows a short notice in the header; a newer notice is not cut short by an older timer. */
  function flash(text: string) {
    menuNotice = text;
    setTimeout(() => {
      if (menuNotice === text) menuNotice = '';
    }, 2500);
  }

  /** Inline "Add members" form of a Logos group. */
  let addMembersOpen = $state(false);
  let addMembersText = $state('');
  let addingMembers = $state(false);
  let addMembersError = $state('');

  /** Adds Logos addresses (one per line or comma-separated) to the open Logos group. */
  async function submitAddMembers() {
    const chat = chatsState.selected;
    if (!chat || addingMembers) return;
    const list = addMembersText.split(/[\s,;]+/).filter(Boolean);
    if (!list.length) return;
    if (list.some((m) => !/^[0-9a-fA-F]{64}$/.test(m))) {
      addMembersError = i18n.t('A Logos address is 64 hex characters');
      return;
    }
    addingMembers = true;
    addMembersError = '';
    try {
      await addMembers(chat.id, list);
      addMembersText = '';
      addMembersOpen = false;
      flash(i18n.t('Members added'));
      scenarioLog('reply-sync', 'members-added', { chat: short(chat.id), count: list.length });
    } catch (e) {
      addMembersError = formatError(e);
      error(`[chat] ${chat.id}: add members failed`, e);
    } finally {
      addingMembers = false;
    }
  }

  /** Message whose menu is open, and the point the menu stands at. */
  let menu = $state<{ msg: any; x: number; y: number } | null>(null);
  /**
   * Message marked by "Select", or `null`.
   *
   * A visual frame only: working with the selected message (group actions,
   * quoting) comes with the plugins that are not written yet.
   */
  let selectedMsgId = $state<string | null>(null);
  /** Message awaiting a delete confirmation, and whether it can go to everyone. */
  let deleteTarget = $state<{ msg: any; canEveryone: boolean } | null>(null);
  /** Message being edited in the composer, or `null`. */
  let editing = $state<any | null>(null);
  /** Message being forwarded, or `null`. */
  let forwarding = $state<any | null>(null);
  /** The composer, focused when an edit starts. */
  let composer = $state<HTMLTextAreaElement | null>(null);

  /** Whether the user moderates the open channel's community: may delete others' posts. */
  const canModerate = $derived(
    !!chatsState.selected?.communityId &&
      !!chatsState.communities.find((c) => c.id === chatsState.selected?.communityId)?.canManageUsers
  );

  /** Chats the open message can be forwarded to. */
  const targets = $derived(
    forwardTargets(chatsState.items, chatsState.communities, chatsState.selected?.id)
  );

  /**
   * Opens the menu at the cursor (right mouse button, or a long press on touch).
   *
   * @remarks
   * When text is selected the native menu is left alone: the user wants to copy a
   * part of the message, which the native menu does better.
   */
  function openMenuAtPointer(e: MouseEvent, msg: any) {
    if (window.getSelection()?.toString()) return;
    e.preventDefault();
    menu = { msg, x: e.clientX, y: e.clientY };
  }

  /** Opens the menu under the "⋯" button, right edges aligned. */
  function openMenuAtButton(e: MouseEvent, msg: any) {
    const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
    menu = { msg, x: rect.right - 176, y: rect.bottom + 4 };
  }

  /** Actions offered for a message; only those status-go would accept. */
  function menuItems(msg: any): MenuItem[] {
    const myKey = statusState.publicKey;
    // The Logos format has no edit or delete operation yet: the domain commands
    // refuse them, so the menu does not offer them.
    const logos = isLogosChat(chatsState.selected ?? {});
    const extras: MenuItem[] = [];
    if (canWrite && !logos && canEditMessage(msg, myKey)) {
      extras.push({ label: i18n.t('Edit'), onSelect: () => startEdit(msg) });
    }
    if (chatsState.selected?.type === 'community') {
      extras.push({ label: i18n.t('Copy link'), onSelect: copyPostLink });
    }
    const mode = logos ? null : deleteMode(msg, myKey, canModerate);
    return buildMenu({
      copy: msg.text ? () => copyText(msg) : undefined,
      select: () => (selectedMsgId = selectedMsgId === msg.id ? null : msg.id),
      send: targets.length > 0 ? () => (forwarding = msg) : undefined,
      extras,
      remove: mode
        ? { onSelect: () => (deleteTarget = { msg, canEveryone: mode === 'everyone' }) }
        : undefined,
    });
  }

  async function copyText(msg: any) {
    try {
      await navigator.clipboard.writeText(msg.text);
      flash(i18n.t('Copied'));
    } catch (e) {
      flash(i18n.t('Copy failed'));
      error('[chat] copy message failed', e);
    }
  }

  /** Puts a message back into the composer for editing. */
  function startEdit(msg: any) {
    editing = msg;
    // The comments page has its own field and fills it from `editing`.
    if (openPostId) return;
    inputText = msg.text ?? '';
    queueMicrotask(() => {
      composer?.focus();
      composer?.setSelectionRange(inputText.length, inputText.length);
    });
  }

  function cancelEdit() {
    editing = null;
    inputText = '';
  }

  /**
   * Sends the edited text.
   *
   * @remarks
   * The feed is updated from the backend's answer, which carries the edited
   * record; without it the text is patched locally. A failed edit puts the text
   * back into the composer, so the user does not lose what they typed.
   */
  async function commitEdit(msg: any, text: string): Promise<boolean> {
    editing = null;
    if (text === msg.text) return true;
    const chat = chatsState.selected;
    if (!chat) return false;
    try {
      // The domain command replaces the text through status-go; the rest of the
      // record (responseTo, clock, …) stays as it was in the feed.
      const updated = await editMessage(chat.id, msg.id, text);
      messages = messages.map((m) =>
        m.id === msg.id ? { ...m, text: updated.content, editedAt: m.editedAt || Date.now() } : m
      );
      scenarioLog('message-menu', 'edited', { message: short(msg.id) });
      return true;
    } catch (e) {
      error(`[chat] edit ${msg.id} failed`, e);
      statusState.errorMsg = formatError(e);
      editing = msg;
      return false;
    }
  }

  /** Saves the edit typed into the feed's composer. */
  async function saveEdit() {
    const msg = editing;
    const text = inputText;
    if (!msg || !text.trim()) return;
    inputText = '';
    if (!(await commitEdit(msg, text))) inputText = text;
  }

  /**
   * Deletes a message for everyone or hides it on this profile.
   *
   * @param msg - Message to delete.
   * @param mode - `everyone` when status-go allows a remote deletion, `me` otherwise.
   * @remarks
   * The confirmation is a dialog with a "Delete for everyone" tick (see
   * `deleteTarget`), not two menu items: the menu says "Delete", and how far the
   * deletion reaches is a decision made once, right before it happens.
   */
  async function removeMessage(msg: any, mode: 'everyone' | 'me') {
    const chat = chatsState.selected;
    if (!chat) return;
    try {
      await deleteMessage(chat.id, msg.id, mode === 'everyone');
      messages = messages.filter((m) => m.id !== msg.id);
      if (openPostId === msg.id) openPostId = null;
      if (editing?.id === msg.id) cancelEdit();
      if (selectedMsgId === msg.id) selectedMsgId = null;
      scenarioLog('message-menu', `deleted-${mode}`, { message: short(msg.id) });
    } catch (e) {
      error(`[chat] delete ${msg.id} failed`, e);
      statusState.errorMsg = formatError(e);
    }
  }

  /** Sends the forwarded message as a new message in the picked chat. */
  async function forwardTo(target: ChatItem) {
    const msg = forwarding;
    if (!msg) return;
    const text = forwardText(msg.text, {
      chat: chatsState.selected?.name ?? '',
      author: isOwn(msg) ? undefined : authorNameOf(msg),
    });
    try {
      await sendMessage(target.id, text, { communityId: target.communityId || '' });
      forwarding = null;
      flash(`${i18n.t('Forwarded to')} ${target.name}`);
      scenarioLog('message-menu', 'forwarded', { to: short(target.id) });
    } catch (e) {
      error(`[chat] forward to ${target.id} failed`, e);
      statusState.errorMsg = formatError(e);
    }
  }

  let isAccepting = $state(false);

  /**
   * Keys of feed posts that are currently expanded.
   *
   * @remarks
   * `SvelteSet` is reactive on its own, so it is neither wrapped in `$state` nor
   * reassigned: reassigning would drop the subscriptions. This state lives in the
   * component and is not persisted; it is a "view for now", not a preference.
   */
  const expandedItems = new SvelteSet<string>();

  function toggleItem(key: string) {
    if (expandedItems.has(key)) expandedItems.delete(key);
    else expandedItems.add(key);
  }

  /** Messages (channel posts and comments) whose long text is expanded. */
  const expandedMessages = new SvelteSet<string>();

  function toggleMessage(key: string) {
    if (expandedMessages.has(key)) expandedMessages.delete(key);
    else expandedMessages.add(key);
  }

  /**
   * Whether a message is long enough to be worth collapsing.
   *
   * @param text - Message body.
   * @returns `true` for long or multi-line text.
   * @remarks
   * The decision is made by length and line count rather than by measuring the
   * rendered element: a measurement would need a post-render pass per message and
   * would flicker on resize.
   */
  function isLongText(text: string | undefined): boolean {
    const value = text || '';
    return value.length > 280 || (value.match(/\n/g)?.length ?? 0) > 3;
  }

  /**
   * Opens a URL with the system handler.
   *
   * @param url - The URL to open.
   *
   * @remarks
   * Neither `<a target="_blank">` nor `plugin-shell.open` is used: WebKitGTK inside
   * a Tauri window often does nothing for such a navigation, because the webview
   * is not obliged to open windows, and `plugin-shell.open` would need the
   * `shell:allow-open` capability, which would let any XSS in the UI launch
   * arbitrary programs. The `open_external` command validates the scheme in Rust
   * and tries to open a Telegram link in Telegram itself.
   */
  /**
   * Opens a link from a feed entry in the system browser, or folds the entry back.
   *
   * @param e - Click inside the rendered entry.
   * @param key - Feed entry key, the same one `expandedItems` holds.
   * @remarks
   * The entry is rendered with `{@html}` from Rust-generated, sanitised markup, so
   * its links are ordinary `<a>` elements; letting the webview navigate would open
   * the page inside the app window, which a Tauri window does not expect. The href
   * is handed to `open_external`, which checks the scheme again.
   *
   * A click anywhere else folds the entry: the same click that opened it closes it,
   * with no separate "show less" control to look for.
   */
  function onFeedEntryClick(e: MouseEvent, key: string) {
    const anchor = (e.target as HTMLElement | null)?.closest?.('a');
    if (anchor) {
      e.preventDefault();
      const href = anchor.getAttribute('href') || '';
      if (href) void openExternal(href);
      return;
    }
    toggleItem(key);
  }

  async function openExternal(url: string) {
    try {
      await invoke('open_external', { url });
    } catch (e) {
      // Foreign content: a failed open must not break the feed. The full address
      // is shown next to it and can be opened manually.
      error('[chat] failed to open link', e);
    }
  }

  /**
   * Channel posts, without the comments that answer them.
   *
   * @remarks
   * Posts and comments come from the same list. A comment is an ordinary message
   * with a non-empty `responseTo`, stored in the same table under the same
   * `local_chat_id`. `MessageByChatID` filters `response_to` only through
   * `thread_id`, and that filter is off while threads are disabled:
   *
   * > If threads are disabled, then we are backwards compatible and messages
   * > in threads are treated as normal messages, so we don't filter them out.
   *
   * Verified live (docs/ru/akk_scheme.md §12): the reply arrives in the common
   * list. Without this split, comments would hang in the feed as ordinary posts.
   */
  const posts = $derived(messages.filter((m) => !isReply(m)));

  /**
   * Comments grouped by the id of their parent post.
   *
   * @remarks
   * A `SvelteMap` rather than `Map`: the map is read from the template, and a plain
   * `Map` is not tracked by Svelte reactivity (`prefer-svelte-reactivity`).
   */
  const repliesByParent = $derived.by(() => {
    const map = new SvelteMap<string, any[]>();
    for (const msg of messages) {
      if (!isReply(msg)) continue;
      const parent = msg.responseTo as string;
      const list = map.get(parent);
      if (list) list.push(msg);
      else map.set(parent, [msg]);
    }
    return map;
  });

  /**
   * Whether the selected chat accepts comments (anyone allowed to post may comment).
   *
   * @remarks
   * An external source is read-only: there is nowhere to post, so the input is absent
   * rather than disabled without explanation (docs/ru/providers_and_dapps.md §9.2).
   *
   * `canPost === false` means a community channel that this account cannot post in.
   * That is exactly the spectated community case: messages are readable, but
   * `Community.CanPost` returns `false` for a non-member. Without this check a browse
   * view would show the input and sending would fail on the server.
   *
   * Writing a post is a separate right; see `canRecordHere`.
   */
  const canWrite = $derived(
    !!chatsState.selected &&
      chatsState.selected.type !== 'external' &&
      !chatsState.selected.isPendingRequest &&
      // Our own request is not accepted yet: the other side cannot read our
      // messages before that, so the composer stays closed.
      !chatsState.selected.isRequestSent &&
      canComment(chatsState.selected.canPost)
  );

  /**
   * Whether a new post can be written in the channel.
   *
   * Both sides write posts in a one-to-one chat, so the rule only applies to
   * channels. In a channel only the author writes posts, except for the `issues`
   * kind where every member may (`canRecord`).
   */
  const canRecordHere = $derived(
    canWrite &&
      canRecord(
        chatsState.selected?.type === 'community' ? chatsState.selected.kind : undefined,
        chatsState.communities.find((c) => c.id === chatsState.selected?.communityId)?.memberRole
      )
  );

  /** Community of the selected channel, needed to send a message. */
  const communityId = $derived(chatsState.selected?.communityId || '');

  /**
   * The subscription backing the selected external source, or `null`.
   *
   * An external chat does not exist in the backend: its id is `feed:<url>` and its
   * content lives in `feedsState`. Messages are therefore taken straight from the
   * subscription instead of `messages`, and the history load below does not run for
   * it.
   */
  const feed = $derived.by(() => {
    const chat = chatsState.selected;
    if (!chat || chat.type !== 'external') return null;
    const url = chat.sourceUrl || chat.id.replace(/^feed:/, '');
    return feedsState.subscriptions.get(url) ?? null;
  });

  /**
   * Heading of every entry in the open feed: the channel name.
   *
   * @remarks
   * An entry's own title is usually its first line, and a feed repeats it under
   * every item; the channel name is what tells one source from another. The line
   * stays the same for all entries on purpose.
   */
  const feedName = $derived(feed?.title || chatsState.selected?.name || '');

  /**
   * Refetches the open subscription when its stored items are old.
   *
   * @remarks
   * The background poll covers the app as a whole; this catches the case the user
   * actually notices — opening a feed that has not been updated since yesterday.
   * The subscription is read through `untrack`: without it the write of the failed
   * fetch (the record changes, `fetchedAt` stays old) would re-run this effect and
   * the failed source would be requested in a loop.
   */
  $effect(() => {
    const chat = chatsState.selected;
    if (!chat || chat.type !== 'external') return;
    const url = feedUrlFromChatId(chat.id);
    if (!url) return;
    const stored = untrack(() => feedsState.subscriptions.get(url));
    if (stored && Date.now() - stored.fetchedAt < FEED_REFRESH_MS) return;
    void refreshFeed(url);
  });

  // Input diagnostics: on chat selection logs which conditions open or close the
  // composer. Read-only, no side effects.
  $effect(() => {
    const chat = chatsState.selected;
    if (!chat) return;
    scenarioLog('reply-sync', 'input-state', {
      chat: short(chat.id),
      type: chat.type,
      isPendingRequest: !!chat.isPendingRequest,
      canPost: chat.canPost ?? null,
      canWrite: canWrite,
      canRecord: canRecordHere,
    });
  });

  /**
   * Polls the open conversation every 10 s.
   *
   * @remarks
   * A message that arrived before the chat was opened, or before the list poll
   * noticed it, would otherwise never reach this screen: there is no poll baseline
   * to compare against here. Requesting a single chat is cheap. The feed is
   * replaced only when something changed, and never cleared first.
   */
  $effect(() => {
    const id = feedChatId;
    if (!id) return;
    const reload = () => {
      fetchMessages(id)
        .then((res) => {
          if (feedChatId !== id) return;
          const before = messages.length;
          if (applyFetched(res.messages, false)) {
            scenarioLog('reply-sync', 'poll-reloaded', { chat: short(id), before, after: res.messages.length });
          }
        })
        .catch(() => {});
    };
    const timer = setInterval(reload, 10_000);
    return () => clearInterval(timer);
  });

  /**
   * Loads the history when another chat opens.
   *
   * @remarks
   * Runs only when the id changes (see {@link feedChatId}); this is the one place
   * that clears the feed and shows the loader. A reply that arrives after the
   * user switched to another chat is dropped.
   */
  $effect(() => {
    const id = feedChatId;
    messages = [];
    hasUnseen = false;
    untrack(() => {
      menu = null;
      forwarding = null;
      if (editing) {
        editing = null;
        inputText = '';
      }
    });
    if (!id) {
      isLoading = false;
      return;
    }
    isLoading = true;

    fetchMessages(id)
      .then((res) => {
        if (feedChatId !== id) return;
        setMessages(res.messages);
        scrollToEnd();
        debug(`[chat] ${id}: loaded ${res.messages.length} messages`);
      })
      .catch((e) => { error(`[chat] ${id}: load messages failed`, e); })
      .finally(() => {
        if (feedChatId === id) isLoading = false;
      });
  });

  /**
   * Reloads the open feed when the `messages.new` signal fires.
   *
   * @remarks
   * The reload skips the clearing step and the loading indicator so the feed does
   * not flicker. `untrack` around the write to `messages` is required: otherwise an
   * effect that both reads and writes `messages` would retrigger itself.
   */
  $effect(() => {
    const signal = statusState.lastMessageSignal;
    const id = feedChatId;
    if (signal === 0 || !id) return;

    // Reload only when the message landed in the open chat. Signals from other
    // chats arrive constantly (channels absent from the list), so without this check
    // the open feed would be reloaded for every one of them.
    if (!statusState.pendingChatIds.has(id)) return;

    untrack(() => {
      statusState.pendingChatIds.delete(id);
      scenarioLog('reply-sync', 'signal', { signal, chat: short(id) });
      fetchMessages(id)
        .then((res) => {
          if (feedChatId !== id) return;
          const before = messages.length;
          applyFetched(res.messages, true);
          scenarioLog('reply-sync', 'reloaded', {
            chat: short(id),
            before,
            after: res.messages.length,
            replies: res.messages.filter((m: any) => isReply(m)).length,
          });
        })
        .catch((e) => scenarioLog('reply-sync', 'error', { error: formatError(e) }, 'warn'));
    });
  });

  /**
   * Display name of a message author.
   *
   * @param msg - Message whose author is needed.
   * @returns "You" for own messages, otherwise the contact name when known, or the
   * shortened key.
   *
   * @remarks
   * A foreign author is not necessarily a contact, so an unknown key is rendered
   * shortened rather than omitted.
   */
  function authorNameOf(msg: any): string {
    if (isOwn(msg)) return i18n.t('You');
    const contact = chatsState.contacts.find((c: any) => c.id === msg.from);
    if (contact) return getDisplayName(contact);
    return msg.from ? `${msg.from.slice(0, 10)}…` : i18n.t('Unknown');
  }

  /**
   * Whether a message was sent by this account.
   *
   * @param msg - Message to test.
   * @returns `true` when the message is outgoing.
   *
   * The backend never writes `from: 'me'`; it puts the sender's public key there, so
   * the key is compared with `statusState.publicKey`. A fallback signal is
   * `outgoingStatus`: status-go fills it only on outgoing messages
   * (`sending`/`sent`/`delivered`), which is the only reliable sign before the
   * profile key has loaded.
   */
  function isOwn(msg: any): boolean {
    if (!msg) return false;
    if (msg.from === 'me') return true;
    if (msg.outgoingStatus) return true;
    // A direct chat is keyed by the uncompressed key, settings carry the
    // uncompressed one, but a channel message's `from` is compressed. A string
    // compare therefore failed inside channels and the own message was shown as
    // a contact, under its random alias.
    return samePublicKey(msg.from, statusState.publicKey);
  }

  async function send() {
    if (editing) {
      await saveEdit();
      return;
    }
    const chat = chatsState.selected;
    if (!inputText.trim() || !chat || !canWrite || !statusState.backendRunning) return;
    const text = inputText;
    inputText = '';
    // In a channel where only the author records posts, the composer at the bottom
    // writes a comment to the last post: the user can answer there, but a new post
    // is not theirs to make.
    const lastPost = posts[posts.length - 1];
    const responseTo = !canRecordHere && lastPost ? String(lastPost.id) : '';
    try {
      // The domain command picks the adapter of the chat: the embedded Logos
      // client for a Logos channel, status-go otherwise; the sent message comes
      // back in the domain shape.
      const sent = await sendMessage(chat.id, text, {
        communityId: isLogosChat(chat) ? '' : communityId,
        responseTo,
      });
      scenarioLog('reply-sync', 'sent', {
        chat: short(chat.id),
        logos: isLogosChat(chat),
        comment: !!responseTo,
      });
      const view = messageToView(sent);
      messages = [
        ...messages,
        // A temporary id when the messenger left it out of the answer: the feed
        // is keyed by id, and two copies without one would collide. The poll
        // replaces the copy with the saved record.
        view.id
          ? view
          : {
              id: `${PENDING_ID_PREFIX}${Date.now()}`,
              text,
              from: statusState.publicKey || 'me',
              timestamp: Date.now(),
              outgoingStatus: 'sending',
              ...(responseTo ? { responseTo } : {}),
            },
      ];
      // An own message always brings the feed to its end, even for a reader above.
      scrollToEnd();
    } catch (e) {
      error(`[chat] ${chat.id}: send failed`, e);
      statusState.errorMsg = "Failed to send message";
    }
  }

  async function declineRequest() {
    const chat = chatsState.selected;
    if (!chat || !statusState.backendRunning) return;
    isAccepting = true;
    try {
      await rejectRequest(chat, chat.id);
    } catch (e: any) {
      statusState.errorMsg = `Failed to reject request: ${formatError(e)}`;
    } finally {
      isAccepting = false;
    }
  }

  async function acceptRequest() {
    const chat = chatsState.selected;
    if (!chat || !statusState.backendRunning) return;
    isAccepting = true;
    try {
      await acceptRequestAndOpen(chat, chat.id);
    } catch (e: any) {
      statusState.errorMsg = `Failed to accept request: ${formatError(e)}`;
    } finally {
      isAccepting = false;
    }
  }
</script>

<div class="h-full flex flex-col bg-card">
  {#if chatsState.rightPanel === 'contactInvite'}
    <ContactInvitePanel />
  {:else if chatsState.rightPanel === 'joinInvite'}
    <JoinInvitePanel />
  {:else if chatsState.rightPanel === 'newChannel'}
    <CreateChannelPanel />
  {:else if chatsState.rightPanel === 'contacts' || !chatsState.selected}
    <ContactsSearchPanel />
  {:else}
    <div class="shrink-0 p-4 border-b border-border flex items-center gap-2">
      <span class="font-bold text-primary truncate">{chatsState.selected.name}</span>
      {#if chatsState.selected.type === 'community' && chatsState.selected.communityId}
        <div class="relative ml-auto">
          <button
            onclick={() => (menuOpen = !menuOpen)}
     class="px-2 py-1 rounded hover:bg-secondary text-muted-foreground"
     aria-label={i18n.t('Channel actions')}
     aria-haspopup="menu"
     aria-expanded={menuOpen}
          >
            ⋯
          </button>
          {#if menuOpen}
     <!--
          A Stauri channel is technically a status-go community, so Status Desktop
          shows it as a community named after the channel with a single `#general`
          channel inside. The menu explains this mismatch instead of hiding it.
        -->
     <div role="menu" class="absolute right-0 top-full mt-1 z-10 min-w-[12rem] rounded-md border border-border bg-card shadow-md py-1 text-sm">
       <p class="px-3 pb-2 pt-1 text-xs text-muted-foreground max-w-[16rem]">
         {i18n.t('In Status Desktop this channel shows as community')} «{chatsState.selected.communityName || chatsState.selected.name}» {i18n.t('with channel')} #general
       </p>
       <button role="menuitem" onclick={copyInvite} class="w-full text-left px-3 py-2 hover:bg-secondary">
         {i18n.t('Copy invite link')}
       </button>
     </div>
          {/if}
        </div>
      {/if}
      {#if chatsState.selected.backend === 'logos' && chatsState.selected.type === 'channel'}
        <div class="relative ml-auto">
          <button
            onclick={() => (menuOpen = !menuOpen)}
            class="px-2 py-1 rounded hover:bg-secondary text-muted-foreground"
            aria-label={i18n.t('Channel actions')}
            aria-haspopup="menu"
            aria-expanded={menuOpen}
          >
            ⋯
          </button>
          {#if menuOpen}
            <div role="menu" class="absolute right-0 top-full mt-1 z-10 min-w-[12rem] rounded-md border border-border bg-card shadow-md py-1 text-sm">
              <button
                role="menuitem"
                onclick={() => { menuOpen = false; addMembersOpen = !addMembersOpen; }}
                class="w-full text-left px-3 py-2 hover:bg-secondary"
              >
                {i18n.t('Add members')}
              </button>
            </div>
          {/if}
        </div>
      {/if}
      {#if menuNotice}
        <span class="text-xs text-muted-foreground">{menuNotice}</span>
      {/if}
      {#if chatsState.selected.type === 'external'}
        <span class="text-xs bg-secondary text-muted-foreground px-2 py-0.5 rounded">
          {i18n.t('External source')}
        </span>
      {/if}
      {#if joinRequests.length > 0}
        <span class="ml-auto text-xs bg-warning/10 text-warning px-2 py-0.5 rounded">
          {i18n.t('Join requests')}: {joinRequests.length}
        </span>
      {/if}
      {#if chatsState.selected.isPendingRequest}
        <span class="text-xs bg-warning/10 text-warning px-2 py-0.5 rounded">{i18n.t('Contact Request')}</span>
      {/if}
    </div>

    {#if joinRequests.length > 0}
      <ul class="p-3 border-b border-border space-y-2 bg-secondary/40">
        {#each joinRequests as request (request.id)}
          <li class="flex items-center gap-2 text-sm">
     <span class="truncate font-mono text-xs">{request.publicKey.slice(0, 16)}…</span>
     <button
       onclick={() => decide(request, true)}
       class="ml-auto h-7 px-3 rounded-md bg-primary text-primary-foreground text-xs"
     >
       {i18n.t('Accept')}
            </button>
     <button
       onclick={() => decide(request, false)}
       class="h-7 px-3 rounded-md border border-border text-xs"
     >
       {i18n.t('Decline')}
     </button>
          </li>
        {/each}
      </ul>
    {/if}

    {#if addMembersOpen && chatsState.selected.backend === 'logos' && chatsState.selected.type === 'channel'}
      <form
        class="p-3 border-b border-border space-y-2 bg-secondary/40"
        onsubmit={(e) => { e.preventDefault(); submitAddMembers(); }}
      >
        <textarea
          bind:value={addMembersText}
          rows="2"
          placeholder={i18n.t('Members (Logos addresses, optional)')}
          aria-label={i18n.t('Members (Logos addresses, optional)')}
          class="w-full border border-input rounded-md px-3 py-2 text-sm bg-background font-mono"
        ></textarea>
        {#if addMembersError}
          <p class="text-xs text-destructive">{addMembersError}</p>
        {/if}
        <div class="flex gap-2">
          <button
            type="submit"
            disabled={addingMembers}
            class="h-8 px-3 rounded-md bg-primary text-primary-foreground text-xs disabled:opacity-50"
          >
            {i18n.t('Add')}
          </button>
          <button
            type="button"
            onclick={() => { addMembersOpen = false; addMembersError = ''; }}
            class="h-8 px-3 rounded-md border border-border text-xs"
          >
            {i18n.t('Cancel')}
          </button>
        </div>
      </form>
    {/if}

    {#if chatsState.selected.isPendingRequest}
      <div class="flex-1 flex flex-col items-center justify-center p-6 gap-6">
        <div class="w-16 h-16 rounded-full bg-warning/10 text-warning flex items-center justify-center font-bold text-3xl">!</div>
        <p class="text-center text-sm text-muted-foreground">"{chatsState.selected.lastMessage}"</p>
        <div class="flex gap-3">
          <button onclick={acceptRequest} disabled={isAccepting} class="px-4 py-2 bg-primary text-primary-foreground rounded-md">
            {isAccepting ? i18n.t('Accepting...') : i18n.t('Accept')}
          </button>
   <button onclick={declineRequest} disabled={isAccepting} class="px-4 py-2 border border-border rounded-md hover:bg-secondary">
     {i18n.t('Reject')}
   </button>
        </div>
      </div>
    {:else if chatsState.selected.type === 'external'}
      <!--
        External feed. A separate branch because the backend holds no messages for
        it: items come from RSS/Atom and live in `feedsState`.

        Text is collapsed with `line-clamp`, not truncated in the data: shortening is
        layout, so clicking an item shows it whole without refetching. Source markup
        is never passed to `{@html}` (docs §9.5).
      -->
      <!--
        `min-h-0` is required: inside `flex flex-col` a child defaults to
        `min-height: auto` and does not shrink, so the list would grow past the panel
        instead of scrolling. Padding sits on the inner `div`: the scrollable area in
        ScrollArea takes `size-full` from the root, so `p-4` on ScrollArea itself
        would eat the height.
      -->
      <ScrollArea class="flex-1 min-h-0">
        <div class="p-4">
        {#if !feed}
          <p class="text-muted-foreground text-sm italic">{i18n.t('Feed not found')}</p>
        {:else if feed.error && feed.items.length === 0}
          <p class="text-destructive text-sm">{feed.error}</p>
        {:else if feed.items.length === 0 && !feed.error && feed.fetchedAt === 0}
          <!-- A subscription is stored before its first fetch: the panel returns at
               once and the app switches here while the feed is still loading. -->
          <p class="text-muted-foreground text-sm italic">{i18n.t('Loading feed...')}</p>
        {:else if feed.items.length === 0}
          <p class="text-muted-foreground text-sm italic">{i18n.t('No items in this feed')}</p>
        {:else}
          <div class="space-y-3">
            {#each feed.items as item (item.url || item.title)}
              {@const key = item.url || item.title}
              {@const open = expandedItems.has(key)}
              <div class="p-3 rounded-md bg-secondary/40">
                {#if item.summary}
                  <!--
                    Collapsed: plain text clamped to four lines. Expanded: the entry's
                    own formatting — paragraphs, emphasis, lists, links. The HTML comes
                    from `html_to_safe_html` in Rust: only a fixed set of tags, every
                    text character escaped, images dropped. Links open through the Rust
                    command, not inside the window.

                    One click opens the entry, the next closes it; a "show more" link
                    below would be a second control for what the entry itself already
                    offers, so there is none.
                  -->
                  <div class="text-sm font-medium text-foreground">{feedName}</div>
                  {#if open}
                    <div
                      class="text-sm leading-relaxed mt-1 break-words [&_p]:mb-2 [&_p:last-child]:mb-0 [&_a]:text-primary [&_a]:underline [&_a]:underline-offset-2 [&_ul]:list-disc [&_ul]:pl-5 [&_ol]:list-decimal [&_ol]:pl-5 [&_li]:mb-0.5 [&_blockquote]:border-l-2 [&_blockquote]:border-border [&_blockquote]:pl-3 [&_blockquote]:text-muted-foreground [&_code]:font-mono [&_code]:text-[0.9em] [&_code]:bg-secondary [&_code]:px-1 [&_code]:rounded"
                      role="button"
                      tabindex="0"
                      aria-expanded={true}
                      onclick={(e) => onFeedEntryClick(e, key)}
                      onkeydown={(e) => {
                        if ((e.target as HTMLElement)?.closest?.('a')) return;
                        if (e.key === 'Enter' || e.key === ' ') {
                          e.preventDefault();
                          toggleItem(key);
                        }
                      }}
                    >
                      <!-- eslint-disable-next-line svelte/no-at-html-tags -- feed HTML is sanitised by html_to_safe_html in Rust -->
                      {@html item.html || item.summary}
                    </div>
                  {:else}
                    <!--
                      A `div`, not a `<button>`: WebKitGTK (the app's engine) lays out a
                      button whose only child is a `-webkit-box` clamp using the
                      *unclamped* height, so the collapsed entry kept the height of the
                      expanded text and left a large blank below itself. A div with
                      `role="button"` lays out correctly — measured in WebKit and in
                      Chromium.
                    -->
                    <div
                      class="text-sm text-muted-foreground mt-1 line-clamp-4 whitespace-pre-line break-words"
                      role="button"
                      tabindex="0"
                      aria-expanded={false}
                      onclick={() => toggleItem(key)}
                      onkeydown={(e) => {
                        if (e.key === 'Enter' || e.key === ' ') {
                          e.preventDefault();
                          toggleItem(key);
                        }
                      }}
                    >
                      {item.summary}
                    </div>
                  {/if}
                {:else}
                  <div class="text-sm font-medium text-foreground">{feedName}</div>
                {/if}

                <div class="flex items-center gap-2 mt-2">
                  {#if item.published_at}
                    <span class="text-[0.625rem] text-muted-foreground shrink-0">
                      {new Date(item.published_at).toLocaleString()}
                    </span>
                  {/if}
                  {#if item.url}
                    <!--
                      The source opens through a Rust command rather than a
                      navigation: `target="_blank"` inside a Tauri window in
                      WebKitGTK often does nothing. The full address is kept in `title`
                      so it can be read and copied when no handler is found.
                    -->
                    <button
                      onclick={() => openExternal(item.url!)}
                      class="text-[0.625rem] text-primary hover:underline truncate max-w-[60%] text-left"
                      title={item.url}
                    >
                      {i18n.t('Open source')}: {item.url}
                    </button>
                  {/if}
                </div>
              </div>
            {/each}
          </div>
        {/if}
        </div>
      </ScrollArea>
    {:else if openPostId && messages.find((m) => m.id === openPostId)}
      {@const openPost = messages.find((m) => m.id === openPostId)}
      <CommentsPage
 post={openPost}
        replies={repliesByParent.get(openPostId) || []}
        authorNameOf={authorNameOf}
 canWrite={canWrite}
        onBack={() => {
          if (editing) editing = null;
          openPostId = null;
        }}
        onSent={(sent) => (messages = [...messages, sent])}
        onMenu={(e, m, fromButton) => (fromButton ? openMenuAtButton(e, m) : openMenuAtPointer(e, m))}
        {editing}
        onSaveEdit={commitEdit}
        onCancelEdit={() => (editing = null)}
      />
    {:else}
      <!-- Message history. Same reason for `min-h-0` and padding on the inner `div`.
           The wrapper is the positioning box for the "new messages" button. -->
      <div class="relative flex-1 min-h-0 flex flex-col">
      <ScrollArea class="flex-1 min-h-0" bind:viewportRef={viewport}>
        <div class="p-4 {chatsState.selected.type === 'community' ? 'bg-background min-h-full' : ''}">
        {#if isLoading}
          <p class="text-muted-foreground text-sm">{i18n.t('Loading messages...')}</p>
        {:else if posts.length === 0}
          <p class="text-muted-foreground text-sm italic">{i18n.t('No messages yet.')}</p>
        {:else if chatsState.selected.type === 'direct'}
          <!--
            Direct chat bubbles. Own messages on the left, the other party's on the
            right. A bubble is 3/4 of the column wide, with a background slightly
            lighter or darker than the column.
          -->
          <div class="flex flex-col gap-2">
            {#each directMessages as msg (msg.id)}
              {#if Number(msg.contentType) === CONTACT_REQUEST}
                <!-- Contact request: name, request text, and a check mark once accepted. -->
                <div class="w-3/4 mx-auto rounded-lg px-3 py-2 border border-border bg-card text-sm">
                  <div class="flex items-center gap-2 mb-1">
                    <span class="text-xs font-semibold text-muted-foreground">{i18n.t('Request')}</span>
                    <span class="font-medium truncate">{authorNameOf(msg)}</span>
                    {#if Number(msg.contactRequestState) === 2}
                      <span class="ml-auto text-success font-bold" title={i18n.t('Accepted')} aria-label={i18n.t('Accepted')}>✓</span>
                    {/if}
                  </div>
                  <div class="whitespace-pre-wrap break-words">{formatMessageText(msg.text, chatsState.contacts)}</div>
                </div>
              {:else}
                <div class="flex {isOwn(msg) ? 'justify-start' : 'justify-end'}">
                  <!-- Right click opens the message menu; the "⋯" button is its keyboard- and touch-reachable twin. -->
                  <!-- svelte-ignore a11y_no_static_element_interactions -->
                  <div
                    class="group relative w-3/4 rounded-lg px-3 py-2 bg-secondary/50 text-sm {editing?.id === msg.id ? 'ring-2 ring-primary/60' : ''} {selectedMsgId === msg.id ? 'ring-2 ring-primary' : ''}"
                    oncontextmenu={(e) => openMenuAtPointer(e, msg)}
                  >
                    <div class="flex items-start justify-between gap-2 mb-0.5">
                      <span class="text-xs text-muted-foreground">{isOwn(msg) ? i18n.t('You') : authorNameOf(msg)}</span>
                      <button
                        onclick={(e) => openMenuAtButton(e, msg)}
                        class="-mr-1 px-1 leading-none text-xs text-muted-foreground hover:text-foreground md:opacity-0 md:group-hover:opacity-100 md:focus:opacity-100"
                        aria-label={i18n.t('Message actions')}
                        aria-haspopup="menu"
                      >
                        ⋯
                      </button>
                    </div>
                    <div class="whitespace-pre-wrap break-words">{formatMessageText(msg.text, chatsState.contacts)}</div>
                    {#if Number(msg.editedAt) > 0}
                      <div class="mt-0.5 text-[0.625rem] text-muted-foreground">{i18n.t('edited')}</div>
                    {/if}
                  </div>
                </div>
              {/if}
            {/each}
          </div>
        {:else}
          <div class="space-y-3">
            {#each posts as post (post.id)}
              {@const replies = repliesByParent.get(post.id) || []}
              {@const postLong = isLongText(post.text)}
              {@const postOpen = expandedMessages.has(post.id)}
              <!--
                A post is a white bubble on the section background, the same shape a
                direct chat uses, so a channel does not look like a different kind of
                screen.
              -->
              <!-- Right click opens the message menu; the "⋯" button is its keyboard- and touch-reachable twin. -->
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <div
                class="group rounded-lg border border-border/60 bg-card px-3 py-2 shadow-sm space-y-1 {editing?.id === post.id ? 'ring-2 ring-primary/60' : ''} {selectedMsgId === post.id ? 'ring-2 ring-primary' : ''}"
                oncontextmenu={(e) => openMenuAtPointer(e, post)}
              >
  <div class="text-sm">
    <div class="flex items-start justify-between gap-2">
      <div class="font-bold">{authorNameOf(post)}</div>
      <button
        onclick={(e) => openMenuAtButton(e, post)}
        class="-mr-1 px-1 leading-none text-xs text-muted-foreground hover:text-foreground md:opacity-0 md:group-hover:opacity-100 md:focus:opacity-100"
        aria-label={i18n.t('Message actions')}
        aria-haspopup="menu"
      >
        ⋯
      </button>
    </div>
    <div class="{postOpen || !postLong ? 'whitespace-pre-wrap' : 'line-clamp-4'} break-words">{formatMessageText(post.text, chatsState.contacts)}</div>
    {#if Number(post.editedAt) > 0}
      <div class="mt-0.5 text-[0.625rem] text-muted-foreground">{i18n.t('edited')}</div>
    {/if}
    {#if postLong}
      <button
        onclick={() => toggleMessage(post.id)}
        class="text-xs text-primary mt-1 hover:underline"
        aria-expanded={postOpen}
      >
        {postOpen ? i18n.t('Show less') : i18n.t('Show more')}
      </button>
    {/if}
  </div>
  <button
           onclick={() => (openPostId = post.id)}
    class="text-xs text-muted-foreground hover:text-foreground mt-1"
         >
    {replies.length > 0 ? `${i18n.t('Comments')} (${replies.length})` : i18n.t('Comment')}
  </button>

                <!--
                  Comments under a post.

                  Each comment carries its author: a channel has many writers, and a
                  line without a name was indistinguishable from the post above it.
                  Long comments collapse the same way the post does.
                -->
                {#if replies.length > 0}
                  <div class="pl-4 space-y-1 border-t border-border/60 pt-1">
                    {#each replies as reply (reply.id)}
                      {@const replyLong = isLongText(reply.text)}
                      {@const replyOpen = expandedMessages.has(reply.id)}
                      <!-- Right click opens the message menu; the "⋯" button is its keyboard- and touch-reachable twin. -->
                      <!-- svelte-ignore a11y_no_static_element_interactions -->
                      <div
                        class="group flex gap-2 text-sm rounded-md {editing?.id === reply.id ? 'ring-2 ring-primary/60' : ''} {selectedMsgId === reply.id ? 'ring-2 ring-primary' : ''}"
                        oncontextmenu={(e) => {
                          e.stopPropagation();
                          openMenuAtPointer(e, reply);
                        }}
                      >
                        <span class="text-muted-foreground shrink-0">↳</span>
                        <div class="{isOwn(reply) ? 'text-primary' : 'text-foreground'} min-w-0 flex-1">
                          <div class="flex items-start justify-between gap-2">
                            <span class="text-xs font-medium text-muted-foreground">{authorNameOf(reply)}</span>
                            <button
                              onclick={(e) => openMenuAtButton(e, reply)}
                              class="px-1 leading-none text-xs text-muted-foreground hover:text-foreground md:opacity-0 md:group-hover:opacity-100 md:focus:opacity-100"
                              aria-label={i18n.t('Message actions')}
                              aria-haspopup="menu"
                            >
                              ⋯
                            </button>
                          </div>
                          <div class="{replyOpen || !replyLong ? 'whitespace-pre-wrap' : 'line-clamp-4'} break-words">{formatMessageText(reply.text, chatsState.contacts)}</div>
                          {#if Number(reply.editedAt) > 0}
                            <div class="text-[0.625rem] text-muted-foreground">{i18n.t('edited')}</div>
                          {/if}
                          {#if replyLong}
                            <button
                              onclick={() => toggleMessage(reply.id)}
                              class="text-xs text-primary mt-1 hover:underline"
                              aria-expanded={replyOpen}
                            >
                              {replyOpen ? i18n.t('Show less') : i18n.t('Show more')}
                            </button>
                          {/if}
                        </div>
                      </div>
                    {/each}
                  </div>
                {/if}
              </div>
            {/each}
          </div>
        {/if}
        </div>
      </ScrollArea>
      {#if hasUnseen}
        <button
          onclick={scrollToEnd}
          class="absolute bottom-3 left-1/2 -translate-x-1/2 rounded-full px-3 py-1 text-xs shadow-md bg-primary text-primary-foreground hover:bg-primary/90"
        >
          {i18n.t('New messages')} ↓
        </button>
      {/if}
      </div>

      <!--
        Feed input. A channel where the account cannot post still takes comments: the
        composer writes a comment to the last post (see `send`), so it is shown
        whenever writing is allowed at all.
      -->
      {#if canWrite && !openPostId}
        <div class="shrink-0 border-t border-border">
          {#if editing}
            <div class="flex items-center gap-2 px-4 pt-2 text-xs text-muted-foreground">
              <span class="shrink-0 font-medium text-primary">{i18n.t('Editing')}</span>
              <span class="min-w-0 flex-1 truncate">{editing.text}</span>
              <button onclick={cancelEdit} class="shrink-0 hover:text-foreground" aria-label={i18n.t('Cancel editing')}>✕</button>
            </div>
          {/if}
          <!--
            A textarea that grows with the text (`autoGrow`), up to eight lines, then
            scrolls. Enter sends; Shift+Enter breaks the line. While an IME is
            composing, Enter confirms the composition and must not send.
          -->
          <div class="p-4 flex items-end gap-2">
            <textarea
              bind:this={composer}
              bind:value={inputText}
              use:autoGrow={inputText}
              rows="1"
              placeholder={i18n.t('Type a message...')}
              onkeydown={(e) => {
                if (e.key === 'Escape' && editing) {
                  e.preventDefault();
                  cancelEdit();
                } else if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
                  e.preventDefault();
                  send();
                }
              }}
              class="flex-1 resize-none px-3 py-2 border border-input rounded-md bg-background text-foreground text-sm leading-5 focus:outline-none focus:ring-2 focus:ring-ring"
            ></textarea>
            <button onclick={send} class="px-4 py-2 bg-primary text-primary-foreground rounded-md text-sm font-medium">
              {editing ? i18n.t('Save') : i18n.t('Send')}
            </button>
          </div>
        </div>
      {:else if chatsState.selected.isRequestSent}
        <!--
          Our own request: no Accept/Reject (they belong to the other side) and no
          composer until the contact answers.
        -->
        <div class="shrink-0 p-4 border-t border-border text-sm text-muted-foreground">
          {i18n.t('Contact request sent. Waiting for acceptance.')}
        </div>
      {:else if chatsState.selected.canPost === false}
        <div class="shrink-0 p-4 border-t border-border text-sm text-muted-foreground">
          {i18n.t('You cannot post in this channel')}
        </div>
      {/if}
    {/if}
  {/if}
</div>

{#if menu}
  <ContextMenu
    x={menu.x}
    y={menu.y}
    items={menuItems(menu.msg)}
    label={i18n.t('Message actions')}
    onClose={() => (menu = null)}
  />
{/if}

{#if deleteTarget}
  <ConfirmDialog
    title={i18n.t('Delete message?')}
    message={deleteTarget.canEveryone
      ? i18n.t('The message disappears for everyone in this conversation.')
      : i18n.t('The message disappears on your devices only. Others will still see it.')}
    checkbox={deleteTarget.canEveryone
      ? { label: i18n.t('Delete for everyone'), checked: false }
      : undefined}
    confirmLabel={i18n.t('Delete')}
    destructive={true}
    onConfirm={(everywhere) => {
      const target = deleteTarget;
      deleteTarget = null;
      if (target) void removeMessage(target.msg, everywhere ? 'everyone' : 'me');
    }}
    onCancel={() => (deleteTarget = null)}
  />
{/if}

{#if forwarding}
  <ForwardDialog
    targets={targets}
    preview={forwarding.text}
    onPick={forwardTo}
    onClose={() => (forwarding = null)}
  />
{/if}
