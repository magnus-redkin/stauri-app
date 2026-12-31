/**
 * Mapping of the domain model into the shapes the chat UI already renders.
 *
 * The list rows are `ChatItem` and the feed is a status-go message shape; both
 * stay as they are while the UI moves onto the domain model. The mapping is
 * pure so it is covered by unit tests.
 */
import type { ChatItem } from '$lib/sections/chat/ChatLeft.svelte';
import type { ChatBackend, DomainChannel, DomainMessage } from './api';

/** Shorten a Logos address for display: `0x1234…abcd`. */
export function shortAddress(address: string): string {
  const value = address.trim();
  if (value.length <= 14) return value;
  return `${value.slice(0, 8)}…${value.slice(-4)}`;
}

/**
 * Title of a Logos channel for the list and the header.
 *
 * A group carries its name. A direct conversation has no name in libchat: the
 * peer's account is the other member of the conversation (when the roster is
 * known and the client address is too).
 */
export function channelTitle(channel: DomainChannel, ownAddress?: string): string {
  const title = channel.title.trim();
  if (title) return title;
  if (channel.kind === 'direct') {
    const peer = channel.members.find((m) => !ownAddress || m !== ownAddress);
    if (peer) return shortAddress(peer);
    return 'Direct chat';
  }
  return 'Group';
}

/**
 * Peer account of a Logos direct channel: the member that is not us.
 *
 * @param channel - Direct channel from the domain layer.
 * @param ownAddress - Our Logos address, when known.
 * @returns The peer address, or `undefined` when it cannot be told apart.
 */
export function directPeer(channel: DomainChannel, ownAddress?: string): string | undefined {
  if (channel.kind !== 'direct') return undefined;
  if (ownAddress) return channel.members.find((m) => m !== ownAddress);
  return channel.members.length === 1 ? channel.members[0] : undefined;
}

/** A Logos channel as a list row. */
export function channelToChatItem(channel: DomainChannel, ownAddress?: string): ChatItem {
  return {
    id: channel.id,
    name: channelTitle(channel, ownAddress),
    lastMessage: '',
    // A direct channel is a 1:1 chat; a group is shown as a channel row, the
    // same way a Status channel without a community is.
    type: channel.kind === 'direct' ? 'direct' : 'channel',
    sortTs: 0,
    unreadCount: channel.unread_count || 0,
    canPost: channel.live && !channel.history_only,
    backend: channel.backend,
    address: directPeer(channel, ownAddress),
  };
}

/** One domain message in the status-go shape the feed renders. */
export function messageToView(message: DomainMessage): any {
  return {
    id: message.id,
    chatId: message.channel_id,
    from: message.from_self ? 'me' : message.sender,
    text: message.content,
    timestamp: Math.floor(message.timestamp_ms / 1000),
    // status-go's outgoing status; the feed checks it for the delivery mark.
    outgoingStatus: message.from_self ? (message.delivered ? 'delivered' : 'sent') : '',
    contentType: 1,
    delivered: message.delivered,
    fromSelf: message.from_self,
    // status-go keeps a Lamport clock here; the feed only checks that it is set.
    editedAt: message.edited ? 1 : 0,
  };
}

/** Whether a list row belongs to the Logos format. */
export function isLogosChat(item: { backend?: ChatBackend }): boolean {
  return item.backend === 'logos';
}
