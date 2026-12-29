/**
 * The chats Notes uses as its transport, and hiding them from the chat list.
 *
 * @remarks
 * The notes log travels as JSON messages in the `general` channel of a private
 * community, and the community id as a pointer message in a public chat derived
 * from the profile key (`notes_sync.rs`). To status-go both are ordinary chats, so
 * the chat list showed them: raw records such as
 * `{"v":1,"op":"update",…}` under "you", with a "Comment" button. They are not
 * extra notes — they are the notes themselves, in transit — so they are hidden
 * rather than deleted.
 *
 * The ids come from Rust (`notes_transport_command`, the Notes core module), which
 * derives the topic the same way the module's pull does and reads the pointer from
 * local history without creating anything: a profile that never used Notes gets no
 * Notes community from opening the chat list.
 */
import { invoke } from '@tauri-apps/api/core';
import type { Community } from '$lib/status/types';
import { debug } from '$lib/utils/log';

/** The two transport chats; `community` is null until the pointer is known. */
export interface NotesTransport {
  topic: string;
  community: string | null;
}

let cached: { key: string; value: NotesTransport } | null = null;

/**
 * The transport chats of the signed-in profile.
 *
 * @param publicKey - The profile's key; the cache belongs to one profile.
 * @returns The ids, or `null` when they cannot be read (no messenger yet).
 * @remarks
 * Cached once the community is known: it never changes for a profile. Until then
 * every call asks again, so the first pull's community is picked up by the next
 * list reload.
 */
export async function notesTransport(publicKey: string): Promise<NotesTransport | null> {
  if (cached && cached.key === publicKey && cached.value.community) return cached.value;
  try {
    const value = await invoke<NotesTransport>('notes_transport_command');
    cached = { key: publicKey, value };
    return value;
  } catch (e) {
    debug('[notes] transport ids unavailable:', e);
    return cached?.key === publicKey ? cached.value : null;
  }
}

/**
 * Records the community a pull reported, so the list hides it without asking.
 *
 * @param publicKey - The profile's key.
 * @param community - The community id reported by a Notes pull.
 */
export function rememberNotesCommunity(publicKey: string, community: string): void {
  if (!community) return;
  if (cached && cached.key === publicKey) cached = { key: publicKey, value: { ...cached.value, community } };
}

/** Forgets the ids, on sign-out: the next profile has its own. */
export function resetNotesTransport(): void {
  cached = null;
}

/**
 * Removes the transport chats from what the chat list is built of.
 *
 * @param previews - `wakuext_chats` records.
 * @param communities - `wakuext_communities` records.
 * @param transport - The ids; `null` leaves everything as is.
 * @returns The same lists without the pointer chat, the notes community and its
 *   channels.
 */
export function withoutNotesTransport<P extends { id: string; communityId?: string }, C extends Community>(
  previews: P[],
  communities: C[],
  transport: NotesTransport | null
): { previews: P[]; communities: C[] } {
  if (!transport) return { previews, communities };
  const topic = transport.topic.toLowerCase();
  const community = transport.community?.toLowerCase() ?? '';
  const isTransportCommunity = (id: string | undefined) => !!community && (id ?? '').toLowerCase() === community;
  return {
    previews: previews.filter((p) => p.id.toLowerCase() !== topic && !isTransportCommunity(p.communityId)),
    communities: communities.filter((c) => !isTransportCommunity(c.id)),
  };
}
