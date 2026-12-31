/**
 * Messaging domain boundary: the Rust Messaging module (`src-tauri/src/chat/`).
 *
 * Channels and messages of both formats come here in one shape; the format
 * (`backend`: `status` or `logos`) is a field of the channel, not a user choice.
 * The old status-go calls in `$lib/status/messaging.ts` stay for the parts the
 * domain commands do not cover yet.
 */
import { invoke } from '@tauri-apps/api/core';

/** `status` — old format through status-go; `logos` — new format, embedded client. */
export type ChatBackend = 'status' | 'logos';

export type ChannelKind = 'direct' | 'group';

/** One conversation as the Rust domain model describes it. */
export interface DomainChannel {
  id: string;
  backend: ChatBackend;
  kind: ChannelKind;
  title: string;
  description: string;
  members: string[];
  live: boolean;
  history_only: boolean;
  active: boolean;
  muted: boolean;
  unread_count: number;
  community_id: string | null;
}

/** One message as the Rust domain model describes it. */
export interface DomainMessage {
  id: string;
  channel_id: string;
  /** Sender key, or `"me"` for a local echo. */
  sender: string;
  content: string;
  timestamp_ms: number;
  delivered: boolean;
  from_self: boolean;
  /** The text was replaced after sending (Status only). */
  edited: boolean;
}

export interface MessagesPage {
  messages: DomainMessage[];
  cursor: string;
}

/** All channels of the signed-in profile in both formats. */
export async function listChannels(): Promise<DomainChannel[]> {
  return await invoke<DomainChannel[]>('messaging_channels');
}

/** One page of a channel's history, newest first. */
export async function listMessages(
  channelId: string,
  limit = 50,
  cursor = ''
): Promise<MessagesPage> {
  return await invoke<MessagesPage>('messaging_messages', { channelId, limit, cursor });
}

/**
 * Sends a text message to a channel of either format and returns the sent
 * message. `communityId` and `responseTo` are the Status comment fields; a
 * Logos channel takes only the text.
 */
export async function sendMessage(
  channelId: string,
  text: string,
  options: { communityId?: string; responseTo?: string } = {}
): Promise<DomainMessage> {
  return await invoke<DomainMessage>('messaging_send', {
    channelId,
    text,
    communityId: options.communityId || null,
    responseTo: options.responseTo || null,
  });
}

/**
 * Creates a direct chat with `peer`. The format follows the address: 64 hex
 * digits open a Logos direct conversation; a Status key sends a contact request.
 */
export async function createDirect(peer: string): Promise<DomainChannel> {
  return await invoke<DomainChannel>('messaging_create_direct', { peer });
}

/** Creates a Logos group (a channel), adding `members` (Logos addresses) when given. */
export async function createGroup(
  name: string,
  description: string,
  members: string[] = []
): Promise<DomainChannel> {
  return await invoke<DomainChannel>('messaging_create_group', { name, description, members });
}

/** Creates a Status channel (the AKK scheme: a community holding one channel). */
export async function createStatusChannel(
  name: string,
  description: string,
  kind: 'news' | 'request' | 'issues'
): Promise<DomainChannel> {
  return await invoke<DomainChannel>('messaging_create_status_channel', { name, description, kind });
}

/**
 * Replaces the text of an own Status message and returns the updated message.
 * Logos messages cannot be edited yet.
 */
export async function editMessage(
  channelId: string,
  messageId: string,
  text: string
): Promise<DomainMessage> {
  return await invoke<DomainMessage>('messaging_edit_message', { channelId, messageId, text });
}

/**
 * Deletes a Status message: for everyone, or only on this profile's devices.
 * Logos messages cannot be deleted yet.
 */
export async function deleteMessage(
  channelId: string,
  messageId: string,
  forEveryone: boolean
): Promise<void> {
  await invoke('messaging_delete_message', { channelId, messageId, forEveryone });
}

/** Adds members (Logos addresses) to a Logos group. */
export async function addMembers(channelId: string, members: string[]): Promise<void> {
  await invoke('messaging_add_members', { channelId, members });
}
