/**
 * Who a transfer can go to: the user's other accounts and the contacts that made
 * an address known.
 *
 * @remarks
 * A contact's chat key is not a wallet address: the two are different keys
 * derived from the same seed phrase, and money sent to an address derived from
 * the chat key reaches no wallet. status-go knows a contact's wallet address in
 * two cases only:
 *
 * - the contact shared accounts in their profile (`ProfileShowcase.accounts`);
 * - the contact has a verified ENS name, which resolves to an address.
 *
 * A mutual contact with neither is still listed, disabled, with the reason —
 * otherwise the user would wonder why a friend is missing.
 */
import { getDisplayName } from '$lib/utils/user';

/** One candidate; `value` goes into the "To" field. */
export interface RecipientCandidate {
  id: string;
  title: string;
  subtitle?: string;
  /** An address or an ENS name; empty when the candidate cannot be picked. */
  value: string;
  kind: 'own' | 'contact';
  /** Set when `value` is empty: why the row cannot be picked. */
  reason?: 'no-address';
}

/** An account the contact shared, as `GetProfileShowcaseForContact` returns it. */
export interface SharedAccount {
  address: string;
  name?: string;
}

/** Shortens `0x1234…abcd` for a second line. */
export function shortAddress(address: string): string {
  return address.length > 14 ? `${address.slice(0, 8)}…${address.slice(-6)}` : address;
}

/**
 * Builds the candidate list.
 *
 * @param ownAccounts - The profile's wallet accounts (`walletState.accounts`).
 * @param sendingFrom - The address the transfer leaves from; not offered as a target.
 * @param contacts - `wakuext_contacts` records.
 * @param shared - Accounts each contact shared, by contact id; a missing key means
 *   "not loaded yet", an empty list means "shared nothing".
 * @returns Own accounts first, then contacts by name.
 */
export function recipientCandidates(
  ownAccounts: Array<{ address: string; name?: string }>,
  sendingFrom: string,
  contacts: any[],
  shared: Map<string, SharedAccount[]>
): RecipientCandidate[] {
  const out: RecipientCandidate[] = [];
  const from = sendingFrom.toLowerCase();

  for (const a of ownAccounts) {
    if (!a.address || a.address.toLowerCase() === from) continue;
    out.push({
      id: `own:${a.address.toLowerCase()}`,
      title: a.name || shortAddress(a.address),
      subtitle: a.address,
      value: a.address,
      kind: 'own',
    });
  }

  const mutual = contacts
    .filter((c) => c && c.id && c.mutual && !c.blocked)
    .map((c) => ({ c, name: getDisplayName(c) }))
    .sort((x, y) => x.name.localeCompare(y.name));

  for (const { c, name } of mutual) {
    let offered = 0;
    const seen = new Set<string>();
    for (const acc of shared.get(c.id) ?? []) {
      const key = acc.address?.toLowerCase();
      if (!key || seen.has(key)) continue;
      seen.add(key);
      out.push({
        id: `contact:${c.id}:${key}`,
        title: name,
        subtitle: acc.name ? `${acc.name} · ${shortAddress(acc.address)}` : acc.address,
        value: acc.address,
        kind: 'contact',
      });
      offered++;
    }
    // A verified ENS name resolves to the owner's address; the field resolves it
    // and shows the address before the transfer is confirmed.
    const ens = c.ensVerified && typeof c.name === 'string' && c.name.includes('.') ? c.name : '';
    if (ens) {
      out.push({ id: `contact:${c.id}:ens`, title: name, subtitle: ens, value: ens, kind: 'contact' });
      offered++;
    }
    if (offered === 0 && shared.has(c.id)) {
      out.push({ id: `contact:${c.id}:none`, title: name, value: '', kind: 'contact', reason: 'no-address' });
    }
  }
  return out;
}
