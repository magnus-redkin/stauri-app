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

/** Sends a text message to a Logos channel; returns the message id. */
export async function sendLogosMessage(channelId: string, text: string): Promise<string> {
  return await invoke<string>('logos_send_message', { channelId, text });
}

/** Creates a direct Logos conversation and returns it. */
export async function createLogosDirect(peer: string): Promise<DomainChannel> {
  return await invoke<DomainChannel>('logos_create_direct', { peer });
}

/** Creates a Logos group (a channel) and returns it. */
export async function createLogosGroup(name: string, description: string): Promise<DomainChannel> {
  return await invoke<DomainChannel>('logos_create_group', { name, description });
}

/** Adds members (Logos addresses) to a Logos group. */
export async function addLogosMembers(channelId: string, members: string[]): Promise<void> {
  await invoke('logos_add_members', { channelId, members });
}
