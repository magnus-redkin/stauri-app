/**
 * ENS names recorded in the profile.
 *
 * @remarks
 * Registration lives in the ENS plugin (`stauri-dapp-ens`): the plugin names the
 * intent, Stauri queues it and runs the transactions. What stays here is the other
 * half — which names the profile itself knows about. That list is a profile
 * property kept in its database (`ens_getEnsUsernames`), not something read from
 * the chain: reverse resolution (address → name) needs a reverse record, and the
 * Status registrar does not create one.
 *
 * The list is what the interface shows under the display name, and the first name
 * in it fills `preferred-name` — the setting status-go gives precedence over the
 * display name, which also travels to other devices as a synced setting.
 */

import { getEnsUsernames, getSettings, saveSetting } from '$lib/status/wallet';
import { statusState } from './statusStore.svelte';
import { rememberProfileName } from './profileNames';
import { contactsState, loadContacts } from './contactsStore.svelte';
import { applyContacts } from './chatsStore.svelte';
import { debug, info, warn } from '$lib/utils/log';

export const ensState = $state({
  /**
   * Names of this profile recorded in its database (`ens_getEnsUsernames`).
   *
   * @remarks
   * The profile permanently knows about itself through this list, and it is what
   * the profile screen shows under the name.
   */
  profileNames: [] as string[],
});

/** Forgets the names on sign-out; the next sign-in loads them again. */
export function resetEns(): void {
  ensState.profileNames = [];
}

/**
 * Reads the names recorded in the profile.
 *
 * @remarks
 * An error is not propagated: a profile name is decoration, not a condition for
 * the app to work.
 */
export async function loadProfileNames(): Promise<void> {
  if (!statusState.backendRunning) return;

  try {
    const names = await getEnsUsernames();
    ensState.profileNames = names
      .filter((n: any) => n && n.username && n.removed !== true)
      .map((n: any) => String(n.username));
  } catch (e) {
    debug('[ens] failed to read profile names:', e);
  }
}

/**
 * Makes the ENS name the profile's preferred name.
 *
 * @param fullName - The name to use, e.g. `stauri.stateofus.eth`.
 * @remarks
 * status-go has a dedicated setting for this: `preferred-name` (see
 * `multiaccounts/settings/structs.go`). When it is set, it takes precedence over
 * `display-name`, so the profile is shown under its ENS name everywhere, and the
 * value syncs to other devices as `SyncSetting_PREFERRED_NAME`. Writing the
 * `.eth` name into `display-name` instead would overwrite whatever the user
 * called themselves and would not travel as a preferred name.
 *
 * Only an empty `preferred-name` is filled: a name the user chose is never
 * replaced. The display name is left untouched.
 */
async function preferEnsDisplayName(fullName: string): Promise<void> {
  if (!statusState.backendRunning || !fullName) return;
  try {
    const settings = await getSettings();
    const preferred = String(settings?.result?.['preferred-name'] ?? '');
    if (preferred) return;

    await saveSetting('preferred-name', fullName);
    statusState.alias = fullName;
    rememberProfileName(statusState.accountKeyUid, fullName);
    // The own contact record carries the name too; reread it so lists and the
    // chat header show the new one at once.
    await loadContacts(true);
    applyContacts(contactsState.items);
    info(`[ens] preferred name set to ${fullName}`);
  } catch (e) {
    // Not fatal: the name is attached, only the label stays as it was.
    warn('[ens] could not set the preferred name from the ENS name:', e);
  }
}

/**
 * Applies the ENS-name display name for the profile's first name, loading the list if needed.
 *
 * @remarks
 * Called when the profile editor opens, so a profile that attached its name with an
 * older build — or before this rule existed — gets the same treatment without
 * repeating the registration.
 */
export async function ensureDisplayNameFromEns(): Promise<void> {
  if (!statusState.backendRunning) return;
  if (ensState.profileNames.length === 0) await loadProfileNames();
  const name = ensState.profileNames[0];
  if (name) await preferEnsDisplayName(name);
}
