/**
 * Notes core module API.
 *
 * Notes are a permanent core module of Stauri (like Messaging and Wallet), not a
 * plugin: the commands below are Tauri commands of `notes_sync.rs`, and the store
 * of the signed-in profile is keyed by the Rust session.
 */
import { invoke } from '@tauri-apps/api/core';

/** A note as the core module projects it (the winning record of its id). */
export interface NoteItem {
  id: string;
  title: string;
  body: string;
  /** `ts` of the winning record, milliseconds. */
  updated_at: number;
  /** True for a tombstone: the note was deleted and is not listed. */
  deleted: boolean;
  tags: string[];
  /** One of the palette names, or empty. */
  color: string;
}

/** What the editor submits; an empty `id` creates a new note. */
export interface NoteInput {
  id?: string;
  title?: string;
  body?: string;
  tags?: string[];
  color?: string;
}

/** What one pull did. */
export interface NotesSyncReport {
  added: number;
  community: string;
}

/** All notes of the signed-in profile, tombstones included. */
export async function notesList(): Promise<NoteItem[]> {
  return await invoke<NoteItem[]>('notes_list');
}

/** Brings the notes up to date from the network and returns what a pull added. */
export async function notesRefresh(): Promise<NotesSyncReport> {
  return await invoke<NotesSyncReport>('notes_refresh');
}

/** Creates or updates a note and queues its record for the notes channel. */
export async function notesPut(input: NoteInput): Promise<{ id: string }> {
  return await invoke<{ id: string }>('notes_put', { input });
}

/** Deletes a note by appending a tombstone. */
export async function notesRemove(id: string): Promise<{ id: string }> {
  return await invoke<{ id: string }>('notes_remove', { id });
}

/**
 * Adds another device to the Logos notes group by its Logos address.
 *
 * The group is created on the first call; once the address is added, the other
 * device reads and writes the same notes with no further steps.
 */
export async function notesLogosAddDevice(address: string): Promise<void> {
  await invoke('notes_logos_add_device', { address });
}
