/**
 * What deleting a profile from this device puts at stake.
 *
 * @remarks
 * Deleting removes the local copy only: databases, keystore, the PIN envelope.
 * Money and NFTs are on chain and stay where they are — but the only way back
 * to them is the seed phrase. That is what the warning is about, and why the
 * balances are listed: a user who sees "0.4 ETH" thinks twice about whether the
 * phrase is really written down.
 *
 * NFTs cannot be listed: Stauri does not pass status-go a collectibles provider
 * key (see `walletSecrets` in `status/api.ts`), so it does not know what NFTs
 * an address holds. The warning says so instead of pretending there are none.
 */
import type { WalletToken } from '$lib/stores/walletStore.svelte';
import { formatBalance } from '$lib/utils/format';
import { CHAIN_NAMES } from '$lib/utils/assetGroups';
import { rememberProfileName } from '$lib/stores/profileNames';
import { seedSavedKey } from '$lib/stores/statusStore.svelte';

/** One non-zero balance shown in the warning. */
export interface AssetAtRisk {
  symbol: string;
  amount: string;
  chain: string;
}

/**
 * Non-zero balances of the profile.
 *
 * @param balances - `walletState.balances`.
 * @returns The balances to list, and how many tokens could not be checked (their
 *   network did not answer): those may hold funds the list does not show.
 */
export function assetsAtRisk(balances: WalletToken[]): { assets: AssetAtRisk[]; unchecked: number } {
  const assets: AssetAtRisk[] = [];
  let unchecked = 0;
  for (const t of balances) {
    if (t.hasError) {
      unchecked++;
      continue;
    }
    if (!t.balance || /^0+$/.test(t.balance)) continue;
    assets.push({
      symbol: t.symbol,
      amount: formatBalance(t.balance, t.decimals),
      chain: CHAIN_NAMES[t.chainId] ?? `chain ${t.chainId}`,
    });
  }
  return { assets, unchecked };
}

/**
 * Whether the delete button may be pressed.
 *
 * @param state - The confirmations the dialog collected.
 * @remarks
 * The phrase confirmation is always required. The funds confirmation is
 * required only when there are funds, or when some networks could not be
 * checked — "we could not look" is not "there is nothing".
 */
export function canConfirmDeletion(state: {
  phraseConfirmed: boolean;
  fundsConfirmed: boolean;
  hasAssets: boolean;
  unchecked: number;
}): boolean {
  if (!state.phraseConfirmed) return false;
  if ((state.hasAssets || state.unchecked > 0) && !state.fundsConfirmed) return false;
  return true;
}

/**
 * Removes what the frontend kept in `localStorage` for a profile.
 *
 * @param keyUid - The deleted profile.
 * @remarks
 * The display name cached for the entry screen and the "seed phrase written down"
 * flag. Both are keyed by the profile, so a later restore of the same profile would
 * otherwise show its old name and, worse, claim the phrase was confirmed for a copy
 * that never showed it. Storage failures are ignored: these are caches.
 */
export function forgetProfileTraces(keyUid: string): void {
  if (!keyUid) return;
  // An empty name removes the cached one (see `rememberProfileName`).
  rememberProfileName(keyUid, '');
  if (typeof localStorage === 'undefined') return;
  try {
    localStorage.removeItem(seedSavedKey(keyUid));
  } catch {
    // Storage unavailable: nothing to forget.
  }
}
