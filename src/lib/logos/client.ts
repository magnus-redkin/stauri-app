/**
 * Logos client boundary: the embedded `logos-chat` client of the signed-in profile.
 *
 * The client lives in Rust (`src-tauri/src/chat/logos.rs`) and is opened after
 * the profile password is known: the database key is derived from it there and
 * never crosses the IPC boundary. Opening starts the embedded logos-delivery
 * node, which takes a few seconds, so sign-in does not wait for it.
 */
import { invoke } from '@tauri-apps/api/core';
import { info, warn } from '$lib/utils/log';
import { formatError } from '$lib/utils/errors';

/** What the interface needs to know about the open Logos client. */
export interface LogosInfo {
  /** Logos address of this installation (the "delivery address"). */
  address: string;
  /** Installation label (signer key) of this client. */
  installation: string;
  /** Network preset of the embedded node (`logos.test` by default). */
  preset: string;
  /** Directory holding `chat.db`, `app.db` and the node's `data/`. */
  profile_dir: string;
}

let current: LogosInfo | null = null;

/** Info of the open client, or `null` when it is closed. */
export function logosInfo(): LogosInfo | null {
  return current;
}

/**
 * Opens the Logos client of the signed-in profile.
 *
 * Not awaited by sign-in: the node starts in the background and a failure is
 * logged, leaving the Status format working as before.
 *
 * @param password - Profile password; used only in Rust to derive the database key.
 */
export async function startLogos(password: string): Promise<void> {
  if (!password) return;
  try {
    current = await invoke<LogosInfo>('logos_open', { password });
    info(`[logos] client opened address=${current?.address ? 'yes' : 'no'}`);
  } catch (e) {
    current = null;
    warn('[logos] open failed:', formatError(e));
  }
}

/** Closes the Logos client, if open. Never throws. */
export async function closeLogos(): Promise<void> {
  current = null;
  try {
    await invoke('logos_close');
  } catch (e) {
    warn('[logos] close failed:', formatError(e));
  }
}

/** Asks the backend whether a Logos client is open. */
export async function refreshLogosStatus(): Promise<LogosInfo | null> {
  try {
    current = await invoke<LogosInfo | null>('logos_status');
  } catch {
    current = null;
  }
  return current;
}
