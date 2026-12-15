/**
 * Standard menu for every context action in the app.
 *
 * The same four actions sit in the same order wherever something can be copied,
 * picked, sent elsewhere or deleted: Copy, Select, Send, then the case-specific
 * extras, then Delete last. A screen passes only what applies to it, and the menu
 * skips the rest — a message without text gets no Copy, a chat row gets no Send.
 *
 * `Select` is a visual state for now: it draws a frame around the row. Working
 * with the selected item (group actions, quoting, dragging) belongs to the
 * plugins that come later; the item exists now so the habit and the layout are in
 * place.
 */
import { i18n } from '$lib/i18n';
import type { MenuItem } from '$lib/components/ContextMenu.svelte';

/** What a screen can put into the menu. */
export interface MenuActions {
  copy?: () => void;
  select?: () => void;
  send?: () => void;
  /** Extra items of this screen, between "Send" and "Delete". */
  extras?: MenuItem[];
  /** Deletion or removal, always the last item. */
  remove?: { label?: string; onSelect: () => void };
}

/**
 * Builds the menu from the actions a screen supports.
 *
 * @param actions - Callbacks for the standard items, extras and removal.
 * @returns Items in rendering order; absent actions are left out.
 */
export function buildMenu(actions: MenuActions): MenuItem[] {
  const items: MenuItem[] = [];
  if (actions.copy) items.push({ label: i18n.t('Copy'), onSelect: actions.copy });
  if (actions.select) items.push({ label: i18n.t('Select'), onSelect: actions.select });
  if (actions.send) items.push({ label: i18n.t('Send'), onSelect: actions.send });
  if (actions.extras) items.push(...actions.extras);
  if (actions.remove) {
    items.push({
      label: actions.remove.label ?? i18n.t('Delete'),
      destructive: true,
      onSelect: actions.remove.onSelect,
    });
  }
  return items;
}
