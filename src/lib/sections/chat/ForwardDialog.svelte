<!--
  Forward a message: pick a chat or a channel.

  The list is prepared by the caller (`forwardTargets`): only chats where the user
  may start a new message. The dialog itself is the shared `PickDialog`, the same
  one the wallet's "To" field opens.
-->
<script lang="ts">
  import { i18n } from '$lib/i18n';
  import PickDialog, { type PickItem } from '$lib/components/PickDialog.svelte';
  import type { ChatItem } from './ChatLeft.svelte';

  let {
    targets,
    preview,
    onPick,
    onClose,
  }: {
    targets: ChatItem[];
    /** The text being forwarded, shown so the user sees what goes out. */
    preview: string;
    onPick: (chat: ChatItem) => Promise<void>;
    onClose: () => void;
  } = $props();

  const items = $derived<PickItem[]>(
    targets.map((c) => ({ id: c.id, title: c.name, subtitle: c.communityName }))
  );

  async function pick(item: PickItem) {
    const chat = targets.find((c) => c.id === item.id);
    if (chat) await onPick(chat);
  }
</script>

<PickDialog
  title={i18n.t('Forward to')}
  {items}
  {preview}
  emptyText={i18n.t('No chats to forward to')}
  busyText={i18n.t('Sending...')}
  onPick={pick}
  {onClose}
/>
