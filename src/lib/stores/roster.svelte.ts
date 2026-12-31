/**
 * Contacts and channels as one list, for every screen that shows or picks one.
 *
 * The chat list, the contact search and the "forward to" dialog each built their
 * own rows from `chatsState` and `contactsState`, and each second line meant
 * something else: a shortened key here, a community there, nothing at all in the
 * third place. This module is the one place where those rows are built, so the
 * same person looks the same on every screen.
 *
 * Two presentations of the same rows ({@link secondLine}):
 *
 * - `brief` — name and a short second line (community, or the shortened key). For
 *   pickers and compact lists, where the point is to recognise a row.
 * - `full` — name and the beginning of the last message (at most
 *   {@link SNIPPET_LENGTH} characters). For the contact search and the chat list,
 *   where the point is to tell two similar names apart by their latest activity.
 *
 * A contact counts only while it is mutual: an unaccepted or rejected request is
 * not a contact the user can write to, and showing it in search would promise a
 * conversation that cannot open. Pending incoming requests are a separate block
 * of the search panel, with their own Accept/Reject buttons.
 */
import { chatsState, loadChats } from './chatsStore.svelte';
import { contactsState, loadContacts } from './contactsStore.svelte';
import { getDisplayName } from '$lib/utils/user';
import { isMutual } from '$lib/status/contactState';

/** How much of the last message a full row shows. */
export const SNIPPET_LENGTH = 50;

export type RosterKind = 'contact' | 'channel';

/** One row, whatever the presentation. */
export interface RosterEntry {
  kind: RosterKind;
  /** Unique row key across contacts and channels. */
  key: string;
  /** Contact key or chat id: what an action writes to. */
  id: string;
  name: string;
  /** Brief second line: community of a channel, shortened key of a contact. */
  subtitle: string;
  /** Full second line: the beginning of the last message, empty when there is none. */
  lastMessage: string;
  /** The contact record, for actions that need request state. */
  contact?: any;
  /** Chat id of a channel; equal to `id` for contacts (a direct chat keeps the key as id). */
  chatId?: string;
  /**
   * Transport of the conversation: Status contacts are mutual Status records,
   * Logos contacts are Logos direct conversations. The user sees one list.
   */
  backend?: 'status' | 'logos';
  /** Logos address of the peer, for Logos contacts only. */
  address?: string;
}

/**
 * Cuts a message down to the first line, `SNIPPET_LENGTH` characters at most.
 *
 * @param text - Message text as the node returned it.
 * @returns The snippet; newlines become spaces so a multiline message stays one line.
 * @remarks
 * The cut is on code points, not UTF-16 units: slicing a surrogate pair in half
 * leaves a replacement character at the end of the row.
 */
export function clipMessage(text: string | undefined | null): string {
  const flat = String(text ?? '').replace(/\s+/g, ' ').trim();
  if (!flat) return '';
  const chars = [...flat];
  return chars.length > SNIPPET_LENGTH
    ? `${chars.slice(0, SNIPPET_LENGTH - 1).join('')}…`
    : flat;
}

/** Last message of a chat, or an empty string when the list has no such chat. */
function lastMessageOf(chatId: string | undefined): string {
  if (!chatId) return '';
  return chatsState.items.find((c) => c.id === chatId)?.lastMessage ?? '';
}

/**
 * The current roster: mutual contacts and the channels the user keeps.
 *
 * @returns Rows sorted by name, case-insensitively.
 * @remarks
 * Reads both stores, so a call inside `$derived` re-runs when either changes.
 * Call {@link loadRoster} first: this function never talks to the backend.
 */
export function rosterEntries(): RosterEntry[] {
  const contacts: RosterEntry[] = contactsState.items
    .filter((c: any) => isMutual(c) && !c?.blocked)
    .map((c: any) => {
      const id = String(c.id ?? '');
      return {
        kind: 'contact' as const,
        key: `c:${id}`,
        id,
        name: getDisplayName(c),
        subtitle: id ? `${id.slice(0, 10)}…` : '',
        lastMessage: clipMessage(lastMessageOf(id)),
        contact: c,
        chatId: id,
      };
    });

  // Logos correspondents: a Logos direct conversation is the accepted contact
  // of the new format. They join the same list as the Status contacts, with
  // the address as the brief second line, so search and pickers never ask the
  // user which transport a person is on.
  const logosContacts: RosterEntry[] = chatsState.items
    .filter((c) => c.backend === 'logos' && c.type === 'direct' && c.address)
    .map((c) => {
      const address = String(c.address ?? '');
      return {
        kind: 'contact' as const,
        key: `l:${c.id}`,
        id: c.id,
        name: c.name,
        subtitle: address ? `${address.slice(0, 10)}…` : '',
        lastMessage: clipMessage(c.lastMessage),
        chatId: c.id,
        backend: 'logos' as const,
        address,
      };
    });

  const channels: RosterEntry[] = chatsState.items
    .filter((c) => c.type === 'community' || c.type === 'channel')
    .map((c) => ({
      kind: 'channel' as const,
      key: `h:${c.id}`,
      id: c.id,
      name: c.name || c.id.slice(0, 8),
      subtitle: c.communityName ?? '',
      lastMessage: clipMessage(c.lastMessage),
      chatId: c.id,
    }));

  return [...contacts, ...logosContacts, ...channels].sort((a, b) =>
    a.name.localeCompare(b.name, undefined, { sensitivity: 'base' })
  );
}

/** Rows for a picker or a compact list: name and the brief second line. */
export type RosterMode = 'brief' | 'full';

/**
 * Second line of a row in the given presentation.
 *
 * @param entry - Row from {@link rosterEntries}.
 * @param mode - `brief` for a picker, `full` for search and the chat list.
 * @returns The line to render; empty when there is nothing to say, and the caller
 *   then omits the line.
 */
export function secondLine(entry: RosterEntry, mode: RosterMode): string {
  return mode === 'full' ? entry.lastMessage : entry.subtitle;
}

/**
 * Fetches the roster: chats and contacts in parallel.
 *
 * @param force - Fetch again even when both lists are already loaded.
 * @remarks
 * The request is deliberately one call for both lists: a screen that shows
 * contacts next to channels cannot render a half-updated pair, and the two loads
 * share the same backend round trip pattern (`Promise.all` inside `loadChats` is
 * the same trick).
 */
export async function loadRoster(force = false): Promise<void> {
  await Promise.all([loadContacts(force), loadChats(force)]);
}
