/**
 * The dApps section: installed plugins and external dApps in one list.
 *
 * Both kinds are added from the same address field and both appear on the left. They
 * differ only in where they open: a plugin renders in the section itself (an isolated
 * frame served by Rust), an external dApp opens in its own window and has no access to
 * Stauri. See `docs/en/dapp-connect.md`.
 */
import { invoke } from '@tauri-apps/api/core';
import { i18n } from '$lib/i18n';
import { formatError } from '$lib/utils/errors';
import { warn } from '$lib/utils/log';
import { withTheme } from '$lib/utils/pluginTheme';

/** One row of the section. Matches `DappEntry` in `src-tauri/src/dapps.rs`. */
export interface DappEntry {
  id: string;
  /** `plugin` runs in the section; `external` opens in its own window. */
  kind: 'plugin' | 'external';
  name: string;
  version: string | null;
  /** External dApps: the address the window opens. */
  url: string;
  has_ui: boolean;
  /** Manifest permissions; empty for an external dApp. */
  permissions: string[];
}

/** A newer version found for an installed plugin. Matches `DappUpdate` in Rust. */
export interface DappUpdate {
  id: string;
  name: string;
  from: string;
  to: string;
  /** Every permission of the new manifest, as shown to the user. */
  permissions: string[];
  /** Permissions the new manifest adds to the ones already granted. */
  permissions_added: string[];
}

export const pluginsState = $state({
  items: [] as DappEntry[],
  /** Address typed into the add field. */
  addUrl: '',
  /** What the section shows when no plugin is open: the list or the add form. */
  view: 'list' as 'list' | 'add',
  /** The plugin open in the section, or `null`. One at a time. */
  selected: null as DappEntry | null,
  /** Session address of the open plugin's page. */
  frameUrl: '',
  error: '',
  isAdding: false,
  loaded: false,
  /** Newer versions found at each plugin's source, keyed by id. */
  updates: {} as Record<string, DappUpdate>,
  /** Plugin whose update is being installed. */
  updating: '',
});

/** Reads plugins and external dApps. */
export async function loadDapps(): Promise<void> {
  try {
    pluginsState.items = await invoke<DappEntry[]>('dapp_list');
    pluginsState.loaded = true;
    void refreshUpdates();
  } catch (e) {
    pluginsState.error = formatError(e);
  }
}

/**
 * Asks the host which installed plugins have a newer version at their source.
 *
 * Nothing is downloaded beyond the manifests: the modules arrive only when the
 * user accepts an update.
 */
export async function refreshUpdates(): Promise<void> {
  try {
    const found = await invoke<DappUpdate[]>('dapp_check_updates');
    pluginsState.updates = Object.fromEntries(found.map((u) => [u.id, u]));
  } catch (e) {
    warn('[dapp] update check failed:', e);
  }
}

/**
 * Installs the newer version of a plugin.
 *
 * The manifest is the only authority here, so a version that asks for permissions
 * the installed one did not have is confirmed separately: an update must not gain
 * rights the user never approved. The backend re-fetches the manifest and checks
 * it against the version and permission list shown here.
 */
export async function applyUpdate(entry: DappEntry): Promise<void> {
  const update = pluginsState.updates[entry.id];
  if (!update || pluginsState.updating) return;
  if (update.permissions_added.length > 0) {
    const question = `${i18n.t('New permissions requested')}: ${update.permissions_added.join(', ')}\n\n${i18n.t('Install the update?')}`;
    if (!window.confirm(question)) return;
  }
  pluginsState.updating = entry.id;
  pluginsState.error = '';
  try {
    // The backend fetches the manifest again and checks it against exactly what
    // the user saw here: a manifest that changed in between is refused.
    await invoke('dapp_update', {
      id: entry.id,
      expectedVersion: update.to,
      expectedPermissions: update.permissions,
    });
    if (pluginsState.selected?.id === entry.id) closeDapp();
    await loadDapps();
  } catch (e) {
    pluginsState.error = formatError(e);
  } finally {
    pluginsState.updating = '';
  }
}

/** Adds whatever the address points at: a manifest installs, a page is registered. */
export async function addDapp(): Promise<boolean> {
  const url = pluginsState.addUrl.trim();
  if (!url) {
    pluginsState.error = 'Enter a dApp address';
    return false;
  }
  pluginsState.isAdding = true;
  pluginsState.error = '';
  try {
    await invoke<DappEntry>('dapp_add', { url });
    pluginsState.addUrl = '';
    pluginsState.view = 'list';
    await loadDapps();
    return true;
  } catch (e) {
    pluginsState.error = formatError(e);
    return false;
  } finally {
    pluginsState.isAdding = false;
  }
}

/** Opens a row: a plugin in the section, an external dApp in its own window. */
export async function openDapp(entry: DappEntry): Promise<void> {
  pluginsState.error = '';
  try {
    if (entry.kind === 'external') {
      await invoke('open_dapp', { url: entry.url });
      return;
    }
    // The panel switches at once, with "Opening...": the previous plugin must not
    // stay on screen while the page is fetched.
    pluginsState.frameUrl = '';
    pluginsState.selected = entry;
    pluginsState.frameUrl = withTheme(await invoke<string>('dapp_open', { id: entry.id }));
  } catch (e) {
    pluginsState.error = formatError(e);
    // No half-open panel with a spinner that never ends.
    closeDapp();
    warn(`[dapp] open ${entry.id} failed:`, e);
  }
}

/** Closes the open plugin and returns to the list. */
export function closeDapp(): void {
  pluginsState.selected = null;
  pluginsState.frameUrl = '';
}

/** Switches the section to the add form. */
export function showAddDapp(): void {
  pluginsState.selected = null;
  pluginsState.frameUrl = '';
  pluginsState.view = 'add';
}

/** Removes a row: a plugin with its versions, or an external entry. */
export async function removeDapp(entry: DappEntry): Promise<void> {
  try {
    pluginsState.error = '';
    await invoke('dapp_remove', { id: entry.id });
    if (pluginsState.selected?.id === entry.id) closeDapp();
    await loadDapps();
  } catch (e) {
    pluginsState.error = formatError(e);
  }
}

/** Suggested plugin, offered in the add form as a one-click fill of the address field. */
export const PLUGIN_EXAMPLES: { id: string; icon: string; title: string; sub: string; url: string }[] = [
  {
    id: 'market',
    icon: '◈',
    title: 'Market',
    sub: 'Plugin: coin list with prices, 24-hour change, volume and market cap',
    url: 'https://github.com/magnus-redkin/stauri-dapp-market',
  },
  {
    id: 'ens',
    icon: '◎',
    title: 'ENS',
    sub: 'Plugin: register a .eth name — quote, then confirm in Stauri',
    url: 'https://github.com/magnus-redkin/stauri-dapp-ens',
  },
];
