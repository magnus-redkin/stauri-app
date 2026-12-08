/**
 * Rules for the message menu: what may be done with a message, and where it may be
 * forwarded.
 *
 * @remarks
 * Kept out of the components so the rules can be unit-tested. They mirror what
 * status-go enforces (`internal/protocol/messenger_messages.go`), so the menu does
 * not offer an action the backend would refuse:
 *
 * - edit: only the author, only text-like content (`EditMessage`);
 * - delete for everyone: the author, or a community moderator; a narrower set of
 *   content types (`DeleteMessageAndSend`);
 * - delete for me: any message the user can see (`DeleteMessageForMeAndSync`).
 */
import type { ChatItem } from '$lib/sections/chat/ChatLeft.svelte';
import { canComment, canRecord } from '$lib/status/channelRights';
import { samePublicKey } from '$lib/utils/user';

/** `protobuf.ChatMessage_ContentType` values used here. */
const TEXT_PLAIN = 1;
const STICKER = 2;
const EMOJI = 4;
const IMAGE = 7;
const AUDIO = 8;
const BRIDGE_MESSAGE = 18;

/** Content `EditMessage` accepts. */
const EDITABLE = new Set([TEXT_PLAIN, EMOJI, IMAGE, BRIDGE_MESSAGE]);
/** Content `DeleteMessageAndSend` accepts. */
const DELETABLE = new Set([TEXT_PLAIN, BRIDGE_MESSAGE, STICKER, EMOJI, IMAGE, AUDIO]);

/** Prefix of the id an optimistic copy carries until the backend returns the real one. */
export const PENDING_ID_PREFIX = 'pending-';

/** The subset of a message record the rules read. */
export interface MessageLike {
  id?: string;
  from?: string;
  text?: string;
  contentType?: number | string;
  deleted?: boolean;
  deletedForMe?: boolean;
}

/** How a message can be deleted, if at all. */
export type DeleteMode = 'everyone' | 'me' | null;

/** Whether the record exists on the backend: an optimistic copy has no real id yet. */
function isPersisted(m: MessageLike): boolean {
  return !!m.id && !m.id.startsWith(PENDING_ID_PREFIX);
}

/**
 * Whether a message is shown at all.
 *
 * @remarks
 * `wakuext_chatMessages` keeps deleted messages in its answer and only flags
 * them (`deleted`, `deletedForMe`): the query filters on `hide`, not on deletion.
 */
export function isShown(m: MessageLike): boolean {
  return !m.deleted && !m.deletedForMe;
}

/**
 * Whether the user may edit a message.
 *
 * @param m - The message.
 * @param myKey - The user's public key.
 */
export function canEditMessage(m: MessageLike, myKey: string | undefined): boolean {
  return isPersisted(m) && samePublicKey(m.from, myKey) && EDITABLE.has(Number(m.contentType ?? TEXT_PLAIN));
}

/**
 * How the user may delete a message.
 *
 * @param m - The message.
 * @param myKey - The user's public key.
 * @param canModerate - Whether the user moderates the community the message is in.
 * @returns `everyone` when the message disappears for all participants, `me` when it
 *   can only be hidden locally, `null` when it cannot be deleted (not saved yet).
 */
export function deleteMode(m: MessageLike, myKey: string | undefined, canModerate: boolean): DeleteMode {
  if (!isPersisted(m)) return null;
  const own = samePublicKey(m.from, myKey);
  if ((own || canModerate) && DELETABLE.has(Number(m.contentType ?? TEXT_PLAIN))) return 'everyone';
  return 'me';
}

/**
 * Chats a message can be forwarded to.
 *
 * @param items - The chat list.
 * @param communities - Communities, for the member role in channels.
 * @param excludeId - The chat the message is in.
 * @returns Chats where the user may start a new message, in list order.
 * @remarks
 * A forward lands as a new post, so a channel where only the author posts is
 * excluded even when the user may comment there: a comment needs a post to answer.
 */
export function forwardTargets(
  items: ChatItem[],
  communities: Array<{ id: string; memberRole?: number }>,
  excludeId?: string
): ChatItem[] {
  return items.filter((chat) => {
    if (chat.id === excludeId) return false;
    if (chat.type === 'external') return false;
    if (chat.isPendingRequest || chat.isRequestSent) return false;
    if (!canComment(chat.canPost)) return false;
    if (chat.type === 'community') {
      const role = communities.find((c) => c.id === chat.communityId)?.memberRole;
      return canRecord(chat.kind, role);
    }
    return true;
  });
}

/**
 * Header label of a forwarded message.
 *
 * @remarks
 * English for everyone, not the sender's interface language: the label becomes
 * part of the message text, and a recipient with another language cannot have it
 * translated.
 */
export const FORWARD_LABEL = 'Forwarded from';

/**
 * Text of a forwarded message.
 *
 * @param text - The original text.
 * @param from - The source chat or channel name, and the author's name when the
 *   message is not the user's own.
 * @returns The original text under a one-line header.
 * @remarks
 * status-go has no forward message type, so the provenance travels in the text.
 * The author is named for someone else's message only: without it the recipient
 * would take the words for the sender's, and in a channel many people write.
 */
export function forwardText(text: string, from: { chat: string; author?: string }): string {
  const source = from.chat.trim() || '…';
  const author = from.author?.trim();
  return `↪ ${FORWARD_LABEL} ${source}${author ? ` · ${author}` : ''}\n${text}`;
}

/**
 * A cheap fingerprint of a message list: ids, edit times and deletion flags.
 *
 * @remarks
 * Comparing only the count and the newest id misses an edit or a deletion in the
 * middle of the history: the deleted record stays in the answer with a flag, so the
 * count does not change either.
 */
export function messagesFingerprint(list: Array<MessageLike & { editedAt?: number | string }>): string {
  return list
    .map((m) => `${m.id ?? ''}:${m.editedAt ?? 0}:${m.deleted ? 1 : 0}${m.deletedForMe ? 1 : 0}`)
    .join('|');
}
